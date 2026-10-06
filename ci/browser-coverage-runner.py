"""Drive the original wasm-bindgen tests and retain their actual profile upload."""
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import sys
import threading
import time

from selenium import webdriver
from selenium.webdriver.chrome.service import Service


def main():
    process = subprocess.Popen(
        ["wasm-bindgen-test-runner", *sys.argv[1:]],
        env=dict(os.environ, NO_HEADLESS="1", WASM_BINDGEN_TEST_ADDRESS="127.0.0.1:0"),
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )
    output = queue.Queue()

    def collect():
        for line in process.stdout:
            output.put(line)

    threading.Thread(target=collect, daemon=True).start()
    driver = None
    try:
        address = None
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline and address is None:
            if process.poll() is not None and output.empty():
                raise RuntimeError("upstream test server exited before browser startup")
            try:
                line = output.get(timeout=0.2)
            except queue.Empty:
                continue
            print(line, end="", flush=True)
            match = re.search(r"http://127\.0\.0\.1:\d+", line)
            if match:
                address = match.group()
        if address is None:
            raise RuntimeError("upstream test server startup timed out")
        capability = json.loads(Path(os.environ['WASM_BINDGEN_TEST_WEBDRIVER_JSON']).read_text())
        configured = capability['goog:chromeOptions']
        options = webdriver.ChromeOptions()
        options.binary_location = configured['binary']
        options.add_argument("--headless=new")
        for argument in configured['args']:
            options.add_argument(argument)
        options.set_capability("goog:loggingPrefs", {"browser": "ALL"})
        driver = webdriver.Chrome(service=Service(os.environ['CHROMEDRIVER']), options=options)
        driver.set_page_load_timeout(120)
        driver.execute_cdp_cmd("Page.addScriptToEvaluateOnNewDocument", {"source": """
            window.__coverageLog = [];
            for (const name of ['log', 'error']) {
                const original = console[name].bind(console);
                console[name] = (...args) => {
                    window.__coverageLog.push(args.map(String).join(' '));
                    original(...args);
                };
            }
            window.addEventListener('unhandledrejection', event => {
                window.__coverageError = String(event.reason);
            });
        """})
        driver.get(address)
        deadline = time.monotonic() + 120
        state = {}
        while time.monotonic() < deadline:
            state = driver.execute_script("""
                return {text: (document.getElementById('output')?.textContent || '')
                              + '\\n' + window.__coverageLog.join('\\n'),
                        error: window.__coverageError || null};
            """)
            if state['error'] or 'test result: FAILED' in state['text']:
                raise RuntimeError(state['error'] or 'upstream browser tests failed')
            if re.search(r'test result: ok\. [1-9][0-9]* passed', state['text']):
                driver.set_script_timeout(30)
                captured = driver.execute_async_script("""
                    const done = arguments[0];
                    (async () => {
                        // Import the exact URL loaded by upstream run.js; this is
                        // the already tested module, never a second Wasm instance.
                        const runtime = await import('./wasm-bindgen-test');
                        const bytes = runtime.__owned_test_cov_dump();
                        if (!bytes.byteLength) throw new Error('Empty actual profile');
                        const result = await fetch('/__wasm_bindgen/coverage', {
                            method: 'POST',
                            headers: {'Module-Signature': runtime.__owned_test_module_signature().toString()},
                            body: bytes
                        });
                        if (!result.ok) throw new Error('Upstream profile handler refused data');
                        done({bytes: bytes.byteLength});
                    })().catch(error => done({error: String(error.stack || error)}));
                """)
                if captured.get('error') or not captured.get('bytes'):
                    raise RuntimeError(captured.get('error', 'profile capture failed'))
                print(state['text'], flush=True)
                receipt = {
                    'profile_bytes': captured['bytes'],
                    'browser_version': driver.capabilities['browserVersion'],
                    'driver_version': driver.capabilities['chrome']['chromedriverVersion'],
                    'wasm': str(Path(sys.argv[1]).resolve()),
                }
                Path(os.environ['CVLN_BROWSER_COVERAGE_RECEIPT']).write_text(
                    json.dumps(receipt, sort_keys=True, indent=2) + '\n')
                return
            time.sleep(0.1)
        raise RuntimeError('browser tests did not finish within 120 seconds: ' + state.get('text', ''))
    finally:
        if driver is not None:
            driver.quit()
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)


if __name__ == '__main__':
    main()

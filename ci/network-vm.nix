# Ephemeral guest only. nixpkgs owns QEMU lifecycle; Crow owns job admission.
# Product and upstream executables are compiled once by the coverage job.
{ pkgs, binaries }:
let
  programs = pkgs.stdenv.mkDerivation {
    pname = "cvln-network-programs";
    version = "fixture";
    src = binaries;
    nativeBuildInputs = [ pkgs.autoPatchelfHook ];
    buildInputs = [ pkgs.dbus pkgs.openssl pkgs.stdenv.cc.cc.lib pkgs.zlib ];
    dontBuild = true;
    dontStrip = true; # Preserve instrumented ELF and coverage mapping.
    installPhase = ''
      mkdir -p "$out/bin"
      cp participant veilid-server "$out/bin/"
    '';
  };
  image = pkgs.dockerTools.buildLayeredImage {
    name = "cvln-network";
    tag = "fixture";
    contents = [ programs pkgs.python3 pkgs.cacert ];
    config.Env = [ "PATH=/bin" ];
  };
in pkgs.testers.nixosTest {
  name = "cvln-native-network";
  nodes.machine = { ... }: {
    virtualisation = {
      memorySize = 6144;
      cores = 2;
      diskSize = 12288;
      docker.enable = true;
    };
    environment.systemPackages = [ pkgs.python3 ];
  };
  testScript = ''
    import datetime
    machine.start()
    machine.wait_for_unit("docker.service")
    machine.succeed("docker load -i ${image}", timeout=datetime.timedelta(minutes=5))
    machine.succeed("mkdir -p /fixture/profiles /fixture/tmp")
    machine.succeed("cp ${./network.py} /fixture/network.py")
    try:
        machine.succeed(
            "cd /fixture && CI=1 RUNNER_TEMP=/fixture/tmp "
            "CVLN_NETWORK_IMAGE=cvln-network:fixture "
            "LLVM_PROFILE_FILE=/fixture/profiles/%m-%p.profraw "
            "python3 network.py",
            timeout=datetime.timedelta(minutes=35),
        )
    finally:
        # Export only aggregate report and instrumentation, never member state/keys.
        machine.copy_from_machine("/fixture/network-report.json")
        machine.copy_from_machine("/fixture/profiles")
  '';
}

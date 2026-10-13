FROM ubuntu:latest
RUN apt-get update && apt-get install -y --no-install-recommends libdbus-1-3 libssl3 python3 ca-certificates && rm -rf /var/lib/apt/lists/*
COPY veilid-server participant /usr/local/bin/

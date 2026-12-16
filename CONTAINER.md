# KixDNS container builds

The default branch `routeros` carries two local changes and the container workflow.
The `main` branch tracks [upstream](https://github.com/olicesx/kixdns) by daily fast-forward at 19:17 UTC. Review the [pending upstream changes](https://github.com/YonQua/kixdns/compare/routeros...main) before merging into `routeros`. A conflict stops synchronization. Do not force-sync a diverged mirror.

On pushes to `routeros`, native amd64 and arm64 runners run the library tests, build the Linux musl binary and verify the container executable. Successful builds publish a multi-platform manifest at `ghcr.io/yonqua/kixdns:sha-<full-commit>` and `ghcr.io/yonqua/kixdns:edge`. Pin a verified digest for deployments. The workflow never updates a running resolver or promotes a stable release.

The image contains the executable, CA bundle and license. Supply a configuration directory readable by UID 65532, including any referenced data files. It starts in /etc/kixdns. Configure UDP and TCP listeners on port 5353 inside the container. A host can map a different port to these listeners.

```sh
docker run --rm --read-only \
  -v "$PWD/config:/etc/kixdns:ro" \
  -p 127.0.0.1:5353:5353/udp -p 127.0.0.1:5353:5353/tcp \
  ghcr.io/yonqua/kixdns:edge
```

For RouterOS, import the image matching the device architecture and mount the configuration directory separately. Check veth reachability, file permissions and actual UDP/TCP replies in an isolated network before enabling any forwarding rules. This image does not include a shell.

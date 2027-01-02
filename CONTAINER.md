# KixDNS container builds

The default branch `routeros` integrates reviewed changes for RouterOS. Develop on `feat/**`, `fix/**` or `perf/**`. Pushes to these branches and pull requests targeting `routeros` run read-only validation, including a local image build.
The `main` branch tracks [upstream](https://github.com/olicesx/kixdns) by daily fast-forward at 19:17 UTC. Review the [pending upstream changes](https://github.com/YonQua/kixdns/compare/routeros...main) before merging into `routeros`. A conflict stops synchronization. Do not force-sync a diverged mirror.

On pushes to `routeros` or manual runs on that branch, native amd64 and arm64 runners run the library tests, build the Linux musl binary and verify the container executable. Successful builds publish a multi-platform manifest at `ghcr.io/yonqua/kixdns:sha-<full-commit>` and `ghcr.io/yonqua/kixdns:edge`. Pin a verified digest for deployments. The workflow never updates a running resolver or promotes a stable release.

The image contains the executable, CA bundle and license. Supply a configuration directory readable by UID 65532, including any referenced data files. It starts in /etc/kixdns. Configure UDP and TCP listeners on port 5353 inside the container. A host can map a different port to these listeners.

```sh
docker run --rm --read-only \
  -v "$PWD/config:/etc/kixdns:ro" \
  -p 127.0.0.1:5353:5353/udp -p 127.0.0.1:5353:5353/tcp \
  ghcr.io/yonqua/kixdns:edge
```

For RouterOS, import the image matching the device architecture and mount the configuration directory separately. Check veth reachability, file permissions and actual UDP/TCP replies in an isolated network before enabling any forwarding rules. This image does not include a shell.

## Optional link policy

Leave `KIXDNS_LINK_FILE` unset for ordinary operation. When set, each engine starts offline and samples a regular file every 250 ms. Atomically replace it with the text `online` and a fresh modification time every five seconds. Use a directory mount so renames are visible. A missing, invalid, future-dated or expired heartbeat fails closed. The 15-second lease expires independently of file reads. A fresh marker present at startup is accepted for its remaining lifetime.

Set `KIXDNS_LOCAL_UPSTREAMS` to a comma-separated list of exact trusted upstream strings. The default list is empty. `KIXDNS_LOCAL_RULES` defaults to `cn,baidu,direct,ddns`. Offline forwarding requires an allowed rule, every endpoint on the trusted list and no conditional response actions. Fallback is disabled offline. Static answers and eligible cache entries remain available. Other misses return SERVFAIL. Restart to change these environment variables.

Online fallback policy is unchanged. A transition cancels guarded work when observed, including pending backups. Sampling has a delay and cannot retract packets already sent. Keep an independent network drop route. Check actual DNS answers, expiry, recovery and rollback in isolation before promoting a digest. Keep operational configuration and heartbeat writers outside this repository.

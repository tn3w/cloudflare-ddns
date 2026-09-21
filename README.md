# cloudflare-ddns

Keeps Cloudflare A records pointed at your current public IPv4.
Checks every 5 minutes, updates only records whose IP changed, logs every failure.

## Build

```bash
cargo build --release
```

## Usage

```bash
cloudflare-ddns -c config.toml
cloudflare-ddns -k <token> -z <zone_id> -r example.com -r www.example.com
cloudflare-ddns -c config.toml -r override.example.com   # flags override the file
```

| Flag | Config key | Meaning |
| --- | --- | --- |
| `-c, --config` | | TOML config file |
| `-k, --auth-key` | `auth_key` | API token with `Zone.DNS:Edit`, or global API key |
| `-e, --auth-email` | `auth_email` | account email, only for a global API key |
| `-z, --zone-id` | `zone_id` | zone ID from the domain overview page |
| `-r, --records` | `records` | record names, repeatable; records must already exist |
| `-i, --reload-interval` | `reload_interval` | seconds between checks, default 300 |

See [config.toml.example](config.toml.example). The public IP comes from the first
responding service of ipify, icanhazip, ipinfo and seeip.

## systemd

```bash
sudo useradd -r -s /bin/false cloudflare-ddns
sudo install -m 755 target/release/cloudflare-ddns /usr/local/bin/
sudo install -D -m 600 -o cloudflare-ddns config.toml.example \
    /etc/cloudflare-ddns/config.toml
sudo install -m 644 cloudflare-ddns.service /etc/systemd/system/
sudoedit /etc/cloudflare-ddns/config.toml
sudo systemctl enable --now cloudflare-ddns
journalctl -u cloudflare-ddns -f
```

The unit runs as an unprivileged user with a hardened sandbox.

## License

[Apache-2.0](LICENSE)

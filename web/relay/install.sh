#!/bin/sh
# Installs Limoniter's team relay on a Linux server, or upgrades it in place (its passes and mailbox are kept):
#
#   curl -fsSL https://limoniter.com/relay/install.sh | sudo sh
#   curl -fsSL https://limoniter.com/relay/install.sh | sudo sh -s -- --domain team.example.com
#
#   --domain NAME   a domain that points at this server, for a Let's Encrypt certificate (it uses port 443)
#   --sslip         a Let's Encrypt certificate for this server's own address, named through sslip.io (port 443)
#   --port N        the TCP port (7457, or 443 with a domain)
#   --address A     the address people reach this server by (otherwise it's found, and asked about if private)
#   --name NAME     whose the first pass is
#   --version V     a particular release (otherwise the newest)
#   --from DIR|URL  where the release's files are (otherwise GitHub; a folder works offline)
#   --yes           ask nothing, and answer yes
#
# The download is checked before anything is installed: its SHA-256 against the release's SHA256SUMS.txt, and that
# list's Ed25519 signature against Limoniter's own update key (the same key Limoniter's updates are checked with).
set -eu

PUBLIC_KEY='RWTLBCpiN1tUZmN/cf0yGhIS6tK4U8/sREDB9Yso7RPB2+PKW6LNcleY'
REPO=jolyonralph/limoniter
ROOT=${DESTDIR:-}   # Tests install into a folder of their own, with stand-ins for systemctl and the rest.
PREFIX=$ROOT/opt/limoniter-relay
CONFIG=$ROOT/etc/limoniter-relay/config.toml
DATA=$ROOT/var/lib/limoniter-relay
UNIT=$ROOT/etc/systemd/system/limoniter-relay.service
ACCOUNT=limoniter-relay

DOMAIN='' SSLIP='' PORT='' ADDRESS='' NAME='' VERSION='' FROM='' YES=''
say() { printf '%s\n' "$*"; }
fail() { printf '\nThe relay was not installed: %s\n' "$*" >&2; exit 1; }
need() { if [ $# -lt 2 ] || [ -z "$2" ]; then fail "$1 needs a value."; fi; }
while [ $# -gt 0 ]; do
    case $1 in
        --domain) need "$@"; DOMAIN=$2; shift ;;
        --sslip) SSLIP=1 ;;
        --port) need "$@"; PORT=$2; shift ;;
        --address) need "$@"; ADDRESS=$2; shift ;;
        --name) need "$@"; NAME=$2; shift ;;
        --version) need "$@"; VERSION=${2#v}; shift ;;
        --from) need "$@"; FROM=$2; shift ;;
        --yes|-y) YES=1 ;;
        *) fail "\"$1\" isn't one of its options (see the top of this script)." ;;
    esac
    shift
done

# ask QUESTION DEFAULT: yes or no, from the terminal even when the script itself came down a pipe.
ask() {
    [ -n "$YES" ] && return 0
    answer=''
    if [ -r /dev/tty ] && { printf '%s [%s] ' "$1" "$([ "$2" = y ] && echo Y/n || echo y/N)" >/dev/tty; } 2>/dev/null; then
        read -r answer </dev/tty || answer=''
    fi
    case ${answer:-$2} in [Yy]*) return 0 ;; *) return 1 ;; esac
}
# ask_text QUESTION DEFAULT: a line of text, or the default.
ask_text() {
    answer=''
    if [ -z "$YES" ] && [ -r /dev/tty ] && { printf '%s [%s] ' "$1" "$2" >/dev/tty; } 2>/dev/null; then
        read -r answer </dev/tty || answer=''
    fi
    printf '%s' "${answer:-$2}"
}

[ -n "$ROOT" ] || [ "$(id -u)" = 0 ] || fail "it needs to be run as root: curl -fsSL https://limoniter.com/relay/install.sh | sudo sh"
case $(uname -m) in
    x86_64|amd64) ARCH=x86_64 ;;
    aarch64|arm64) ARCH=aarch64 ;;
    *) fail "this server is $(uname -m), and the relay is built for x86_64 and aarch64 (64-bit ARM, such as a Raspberry Pi 4 or 5 with a 64-bit system)." ;;
esac
SYSTEMD=''
[ -d "$ROOT/run/systemd/system" ] && SYSTEMD=1
command -v openssl >/dev/null 2>&1 || command -v minisign >/dev/null 2>&1 ||
    fail "checking the release's signature needs openssl (or minisign). Install it (apt install openssl, or dnf install openssl) and run this again."

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT INT TERM
# Without minisign, openssl must be able to check an Ed25519 signature (OpenSSL 1.1.1 and later can; LibreSSL, as
# macOS has, and older OpenSSLs can't). Tried first on RFC 8032's second example, so that "doesn't match" later on
# always means the signature, never an openssl that can't tell.
if ! command -v minisign >/dev/null 2>&1; then
    printf '%s' 'MCowBQYDK2VwAyEAPUAXw+hDiVqStwqnTRt+vJyYLM8uxJaMwM1V8Sr0Zgw=' | openssl base64 -d -A >"$WORK/rfc8032.der"
    printf '%s' 'kqAJqfDUyrhyDoILX2QlQKKye1QWUD+Ps3YiI+vbadoIWsHkPhWZbkWPNhPQ8R2MOHsurrQwKu6wDSkWErsMAA==' | openssl base64 -d -A >"$WORK/rfc8032.sig"
    printf 'r' >"$WORK/rfc8032"
    openssl pkeyutl -verify -pubin -keyform DER -inkey "$WORK/rfc8032.der" -rawin -in "$WORK/rfc8032" -sigfile "$WORK/rfc8032.sig" >/dev/null 2>&1 ||
        fail "this system's openssl ($(openssl version 2>/dev/null)) can't check the release's Ed25519 signature: OpenSSL 1.1.1 or later can. Install minisign, or a newer openssl, and run this again."
fi
fetch() {
    case $FROM in
        https://*) curl -fsSL --proto '=https' --tlsv1.2 -o "$WORK/$1" "$FROM/$1" || fail "$FROM/$1 couldn't be downloaded." ;;
        *) cp "$FROM/$1" "$WORK/$1" 2>/dev/null || fail "$FROM/$1 isn't there." ;;
    esac
}
if [ -z "$FROM" ]; then
    if [ -z "$VERSION" ]; then
        latest=$(curl -fsSLI --proto '=https' -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest") || fail "GitHub couldn't be reached to find the newest release."
        VERSION=${latest##*/v}
    fi
    FROM=https://github.com/$REPO/releases/download/v$VERSION
fi
fetch SHA256SUMS.txt
fetch SHA256SUMS.txt.minisig
[ -n "$VERSION" ] || VERSION=$(sed -n "s/.*limoniter-relay-\([0-9.]*\)-$ARCH-linux\.tar\.gz\$/\1/p" "$WORK/SHA256SUMS.txt" | head -n 1)
case $VERSION in ''|*[!0-9.]*) fail "the release's version, \"$VERSION\", isn't one." ;; esac
TARBALL=limoniter-relay-$VERSION-$ARCH-linux.tar.gz
say "Fetching Limoniter team relay $VERSION for ${ARCH}…"
fetch "$TARBALL"

# The list's signature. minisign's files hold, in Base64: "Ed", the key's id (8 bytes) and the 32-byte Ed25519 key;
# the signature line holds "Ed", the key's id and the 64-byte signature of the file; the last line signs that
# signature with the trusted comment after it, so the comment can't be swapped either.
SIG=$WORK/SHA256SUMS.txt.minisig
if command -v minisign >/dev/null 2>&1; then
    minisign -Vqm "$WORK/SHA256SUMS.txt" -x "$SIG" -P "$PUBLIC_KEY" >/dev/null 2>&1 || fail "the release's signature doesn't match Limoniter's key."
else
    b64() { openssl base64 -d -A; }
    hexof() { od -An -tx1 | tr -d ' \n'; }
    printf '%s' "$PUBLIC_KEY" | b64 >"$WORK/key"
    sed -n 2p "$SIG" | b64 >"$WORK/sig"
    [ "$(dd if="$WORK/key" bs=10 count=1 2>/dev/null | hexof)" = "$(dd if="$WORK/sig" bs=10 count=1 2>/dev/null | hexof)" ] ||
        fail "the release is signed with a different key from Limoniter's."
    { printf '\060\052\060\005\006\003\053\145\160\003\041\000'; tail -c 32 "$WORK/key"; } >"$WORK/key.der"
    tail -c 64 "$WORK/sig" >"$WORK/sig.raw"
    { cat "$WORK/sig.raw"; sed -n '3s/^trusted comment: //p' "$SIG" | tr -d '\n'; } >"$WORK/trusted"
    sed -n 4p "$SIG" | b64 >"$WORK/trusted.sig"
    check() { openssl pkeyutl -verify -pubin -keyform DER -inkey "$WORK/key.der" -rawin -in "$1" -sigfile "$2" >/dev/null 2>&1; }
    check "$WORK/SHA256SUMS.txt" "$WORK/sig.raw" || fail "the release's signature doesn't match its list of downloads."
    check "$WORK/trusted" "$WORK/trusted.sig" || fail "the signature's trusted comment has been changed."
fi
expected=$(awk -v f="$TARBALL" '$2 == f || $2 == "*" f { print $1 }' "$WORK/SHA256SUMS.txt")
if command -v sha256sum >/dev/null 2>&1; then actual=$(sha256sum "$WORK/$TARBALL" | cut -d ' ' -f 1)
else actual=$(openssl dgst -sha256 -r "$WORK/$TARBALL" | cut -d ' ' -f 1); fi
if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then fail "$TARBALL isn't what the release's signed list says it should be."; fi
say "Its signature and SHA-256 are Limoniter's."
tar -xzf "$WORK/$TARBALL" -C "$WORK"
PROGRAM=$WORK/limoniter-relay-$VERSION-$ARCH-linux/limoniter-relay
[ -f "$PROGRAM" ] || fail "$TARBALL has no limoniter-relay in it."

# The program, its user, its folders and settings. A new copy goes beside the old and is renamed over it, so a
# running relay carries on until it's restarted.
FIRST=''
[ -f "$DATA/passes.json" ] || FIRST=1
mkdir -p "$PREFIX" "$ROOT/usr/local/bin" "$(dirname "$CONFIG")" "$DATA"
cp "$PROGRAM" "$PREFIX/limoniter-relay.new" && chmod 755 "$PREFIX/limoniter-relay.new" && mv -f "$PREFIX/limoniter-relay.new" "$PREFIX/limoniter-relay"
ln -sf /opt/limoniter-relay/limoniter-relay "$ROOT/usr/local/bin/limoniter-relay"
if ! id "$ACCOUNT" >/dev/null 2>&1; then
    useradd --system --home-dir /var/lib/limoniter-relay --no-create-home --shell /usr/sbin/nologin "$ACCOUNT" 2>/dev/null ||
        adduser -S -D -H -h /var/lib/limoniter-relay -s /sbin/nologin "$ACCOUNT" 2>/dev/null || fail "its user, $ACCOUNT, couldn't be made."
fi
chown "$ACCOUNT:$ACCOUNT" "$DATA" 2>/dev/null || chown "$ACCOUNT" "$DATA"
chmod 700 "$DATA"

if [ ! -f "$CONFIG" ] && [ -z "$DOMAIN" ] && [ -z "$SSLIP" ]; then
    if [ -z "$ADDRESS" ]; then
        found=$(ip -o route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([^ ]*\).*/\1/p')
        [ -n "$found" ] || found=$(hostname -I 2>/dev/null | cut -d ' ' -f 1)
        case $found in
            10.*|192.168.*|172.1[6-9].*|172.2[0-9].*|172.3[01].*|100.6[4-9].*|100.[7-9][0-9].*|100.1[01][0-9].*|100.12[0-7].*)
                say "This server's own address, $found, can only be reached on its local network (a cloud server's provider"
                say "usually gives it a public one too)."
                ADDRESS=$(ask_text "What address will people reach it by?" "$found") ;;
            *) ADDRESS=$found ;;
        esac
    fi
    if [ -z "$YES" ] && [ -z "$PORT" ] && [ -n "$ADDRESS" ] &&
        ask "No domain was given, so it will use a self-signed certificate, which Limoniter checks by its fingerprint. Use a free Let's Encrypt one for $(printf '%s' "$ADDRESS" | tr '.:' '--').sslip.io instead (it needs port 443)?" n; then
        SSLIP=1
    fi
fi
set -- setup --config "$CONFIG" --data "$DATA" --yes
[ -n "$ADDRESS" ] && set -- "$@" --address "$ADDRESS"
[ -n "$DOMAIN" ] && set -- "$@" --domain "$DOMAIN"
[ -n "$SSLIP" ] && set -- "$@" --sslip
[ -n "$PORT" ] && set -- "$@" --port "$PORT"
"$PREFIX/limoniter-relay" "$@" || fail "its settings couldn't be written."
PORT=$(sed -n 's/^port *= *\([0-9]*\).*/\1/p' "$CONFIG")
QUIC=$(sed -n 's/^quic_port *= *\([0-9]*\).*/\1/p' "$CONFIG")

# The service: its own user, a read-only system, its own folder the only one it may write, and the right to a
# port below 1024 only when it's on one.
if [ -n "$SYSTEMD" ]; then
    mkdir -p "$(dirname "$UNIT")"
    {
        printf '[Unit]\nDescription=Limoniter team relay\nDocumentation=https://limoniter.com/relay/\n'
        printf 'After=network-online.target\nWants=network-online.target\n\n[Service]\n'
        printf 'User=%s\nGroup=%s\n' "$ACCOUNT" "$ACCOUNT"
        printf 'ExecStart=/opt/limoniter-relay/limoniter-relay serve --config /etc/limoniter-relay/config.toml\n'
        printf 'Restart=on-failure\nRestartSec=5\nUMask=0077\n'
        printf 'NoNewPrivileges=yes\nProtectSystem=strict\nReadWritePaths=/var/lib/limoniter-relay\nProtectHome=yes\n'
        printf 'PrivateTmp=yes\nPrivateDevices=yes\nProtectKernelTunables=yes\nProtectKernelModules=yes\n'
        printf 'ProtectControlGroups=yes\nRestrictSUIDSGID=yes\nLockPersonality=yes\nRestrictNamespaces=yes\n'
        printf 'RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK\n'
        if [ "$PORT" -lt 1024 ]; then
            printf 'AmbientCapabilities=CAP_NET_BIND_SERVICE\nCapabilityBoundingSet=CAP_NET_BIND_SERVICE\n'
        else
            printf 'CapabilityBoundingSet=\n'
        fi
        printf '\n[Install]\nWantedBy=multi-user.target\n'
    } >"$UNIT"
    systemctl daemon-reload
    systemctl enable --quiet limoniter-relay
    systemctl restart limoniter-relay
fi

# The firewall, if one is on: it says what it needs, and asks. (With address discovery off, UDP port 0 is no port.)
[ "$QUIC" != 0 ] || QUIC=$PORT
if command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q '^Status: active'; then
    say "The firewall (ufw) is on. The relay needs TCP port $PORT and UDP port $QUIC open."
    if ask "Open them (ufw allow $PORT/tcp, ufw allow $QUIC/udp)?" y; then
        ufw allow "$PORT/tcp" >/dev/null && ufw allow "$QUIC/udp" >/dev/null && say "Opened."
    fi
elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
    say "The firewall (firewalld) is on. The relay needs TCP port $PORT and UDP port $QUIC open."
    if ask "Open them (firewall-cmd --permanent --add-port=$PORT/tcp --add-port=$QUIC/udp)?" y; then
        firewall-cmd --quiet --permanent --add-port="$PORT/tcp" --add-port="$QUIC/udp" && firewall-cmd --quiet --reload && say "Opened."
    fi
fi

# Whether it answers. From the server itself, only that it's running and listening can be checked; whether the
# internet can reach it depends on firewalls outside it, which it can't see.
if [ -n "$SYSTEMD" ] && [ -z "$ROOT" ] && command -v curl >/dev/null 2>&1; then
    host=$(sed -n "s/^domain *= *\"\(.*\)\"/\1/p" "$CONFIG")
    wait=15
    [ -n "$host" ] && wait=90
    i=0 code=''
    while [ $i -lt $wait ]; do
        code=$(curl -sk -o /dev/null -w '%{http_code}' --resolve "${host:-localhost}:$PORT:127.0.0.1" "https://${host:-localhost}:$PORT/limoniter/v1/hello" 2>/dev/null || true)
        [ "$code" = 401 ] && break
        sleep 1
        i=$((i + 1))
    done
    say ''
    if [ "$code" = 401 ]; then
        say "It answers on this server. Whether the internet can reach it can't be checked from here: if Limoniter can't"
        say "connect, open TCP port $PORT and UDP port $QUIC in your provider's firewall (often called a security group) too."
    elif [ -n "$host" ]; then
        say "It isn't answering yet: Let's Encrypt hasn't given its certificate. That needs $host to point at this server,"
        say "and port 443 open to the internet. It keeps trying; see what it says with: sudo limoniter-relay logs"
    else
        say "It isn't answering on port $PORT. See why with: sudo limoniter-relay logs"
    fi
fi

say ''
set -- summary --config "$CONFIG"
[ -n "$SYSTEMD" ] || set -- "$@" --stopped
if [ -n "$FIRST" ]; then
    [ -n "$NAME" ] || NAME=$(ask_text "Who is the first relay pass for?" "${SUDO_USER:-first}")
    "$PREFIX/limoniter-relay" "$@" --first-pass "$NAME"
else
    say "Limoniter team relay $VERSION is installed; its passes and mailbox are as they were."
    "$PREFIX/limoniter-relay" "$@"
fi
if [ -z "$SYSTEMD" ]; then
    say ''
    say "This system has no systemd, so the relay isn't running as a service. Start it with:"
    say "  su -s /bin/sh $ACCOUNT -c '/opt/limoniter-relay/limoniter-relay serve --config /etc/limoniter-relay/config.toml'"
fi

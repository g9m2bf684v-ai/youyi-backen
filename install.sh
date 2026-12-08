#!/usr/bin/env bash
#
# Youyi-Backend one-line installer / manager
#
# One-line install (Oxrift-compatible flags; --interface defaults to v2node):
#   curl -fsSLo youyi-install.sh https://raw.githubusercontent.com/g9m2bf684v-ai/youyi-backen/main/install.sh
#   bash youyi-install.sh --interface v2node \
#     --api-host 'https://panel.example.com' --node-id '12' --api-key '<server token>'
#
# Classic UniProxy (per-protocol node), or auto (V2Node first, UniProxy fallback):
#   bash youyi-install.sh --interface v2board --node-type vless ...
#   bash youyi-install.sh --interface auto --node-type vless ...
#
# Commands:
#   install            install or reconfigure (default when only flags are given)
#   add                add another node without touching the running ones
#   update             replace the binary and restart
#   start | stop | restart | status | log | config | uninstall
#
# Both classic panels (v2board / xboard / v3board) and the v2node API are
# supported by the same binary; pick one with --interface (legacy: --panel-type).
#
set -euo pipefail

SCRIPT_VERSION="1.1.0"
DEFAULT_REPO="g9m2bf684v-ai/youyi-backen"

CONF_DIR="${YOUYI_CONF_DIR:-/etc/youyi}"
CONF_FILE="${CONF_DIR}/config.yaml"
STATE_FILE="${CONF_DIR}/nodes.conf"
CERT_DIR="${CONF_DIR}/cert"
BIN="/usr/local/bin/youyi"
CORE="/usr/local/lib/youyi/youyi"
INSTALLER="/usr/local/lib/youyi/install.sh"
SERVICE="youyi"
UNIT="/etc/systemd/system/${SERVICE}.service"
SERVICE_USER="youyi"

REPO_DEFAULT="$DEFAULT_REPO"
REPO="${YOUYI_REPO:-}"
VERSION="${YOUYI_VERSION:-}"
BETA=0
MIRROR="${YOUYI_MIRROR:-}"
DOWNLOAD_URL="${YOUYI_DOWNLOAD_URL:-${YOUYI_BINARY_URL:-}}"
LOCAL_BINARY="${YOUYI_LOCAL_BINARY:-}"

CMD=""
PANEL_URL=""
API_KEY=""
NODE_ID=""
NODE_TYPE=""
PANEL_TYPE=""
CERT_MODE=""
CERT_FILE=""
KEY_FILE=""
SERVER_NAME=""
LISTEN_ADDR=""
CHECK_INTERVAL=""
SUBMIT_INTERVAL=""
NO_START=0
MULTI=0
LOG_ARGS=()
FORCE=0
PURGE=0
DRY_RUN=0
SELF_SIGNED=0
ALLOW_MISSING_CERT=0
EXTRA_SET=()
SET_PAIRS=()

# Runtime
ARCH=""
TAG=""
WORK=""
STAGED_CONFIG=""

if [[ -t 1 ]]; then
    C_RED=$'\033[31m'; C_GREEN=$'\033[32m'; C_YELLOW=$'\033[33m'
    C_BLUE=$'\033[36m'; C_BOLD=$'\033[1m'; C_RESET=$'\033[0m'
else
    C_RED=""; C_GREEN=""; C_YELLOW=""; C_BLUE=""; C_BOLD=""; C_RESET=""
fi
# Informational output goes to stderr so command substitutions such as
# `staged=$(stage_binary)` capture only the value they are meant to return.
log()  { printf '%s[youyi]%s %s\n' "$C_BLUE" "$C_RESET" "$*" >&2; }
ok()   { printf '%s[youyi]%s %s\n' "$C_GREEN" "$C_RESET" "$*" >&2; }
warn() { printf '%s[youyi]%s %s\n' "$C_YELLOW" "$C_RESET" "$*" >&2; }
die()  { printf '%s[youyi]%s %s\n' "$C_RED" "$C_RESET" "$*" >&2; exit 1; }

usage() {
    cat <<'EOF'
Youyi-Backend installer / manager (non-interactive)

Usage:
  bash install.sh [command] [options]

Commands:
  install     install or reconfigure (default)
  add         add another node without replacing running nodes
  update      download a new binary and restart
  start | stop | restart | status
  log [-f]    show the service log
  config      show the generated configuration
  uninstall [--purge]

Panel and node options:
  --interface=TYPE       v2node  = V2Node API only (default)
                         v2board = classic per-protocol UniProxy
                         auto    = V2Node first, then UniProxy
  --api-host=URL         Panel base URL; a trailing "/" is removed
                         (aliases: --panel-url, --url, --host)
  --api-key=KEY          Node communication token
                         (aliases: --panel-key, --token, --key)
  --node-id=ID[,ID]      Node ID(s) assigned to this server
  --node-type=TYPE       vless | vmess | trojan | shadowsocks | hysteria2 |
                         tuic | anytls | mieru
                         (required for --interface=v2board, optional for auto)
  --panel-type=TYPE      Legacy spelling kept for old servers:
                         v2board-uniproxy = classic, v2board = auto,
                         v2node = V2Node, xboard / v3board = classic

  REALITY/TLS node thuong: dung v2board-uniproxy. Neu panel co ca row V2Node
  khac cau hinh, auto (v2board) co the chon nham TLS thay vi REALITY.
  --cert-mode=MODE       none | file (local PEM works for both panel types)
  --cert-file=PATH       certificate PEM for --cert-mode=file
  --key-file=PATH        private key PEM for --cert-mode=file
  --server-name=NAME     TLS/REALITY SNI override
  --listen=ADDR          listener address override (default 0.0.0.0)
  --check-interval=SEC   node config poll interval
  --submit-interval=SEC  traffic report interval
  --set KEY=VALUE        extra binding setting (max_user_staleness,
                         pull_interval, push_interval)
  --self-signed          generate a self-signed certificate for --cert-mode=file
  --allow-missing-cert   install even when certificate files are missing
  --no-start             write everything but do not start the service
  --force                replace an existing node instead of merging
  --multi                add another node without replacing the running ones
  --dry-run              print the configuration and exit

Binary source:
  --version=vX.Y.Z | --version X.Y.Z   release to install (default: latest)
  --beta                 use the binaries committed under dist/ on main
  --repo=OWNER/NAME      GitHub repository (default: g9m2bf684v-ai/youyi-backen)
  --mirror=URL           GitHub mirror prefix, e.g. https://ghproxy.com
  --download-url=URL     download the binary from an explicit URL
  --local-binary=PATH    install a binary already on this machine
  Environment: YOUYI_REPO, YOUYI_MIRROR, YOUYI_VERSION,
               YOUYI_DOWNLOAD_URL (or YOUYI_BINARY_URL), YOUYI_LOCAL_BINARY

Examples:
  # node thuong (UniProxy): VLESS/REALITY, VMess, Trojan, AnyTLS...
  curl -fsSL .../main/install.sh | bash -s -- install \
    --panel-url=https://panel.example.com --api-key=xxx \
    --node-id=266 --node-type=vless --panel-type=v2board-uniproxy

  # AnyTLS/TLS voi cert that
  curl -fsSL .../main/install.sh | bash -s -- install \
    --panel-url=https://panel.example.com --api-key=xxx \
    --node-id=267 --node-type=anytls --panel-type=v2board-uniproxy \
    --cert-mode=file --cert-file=/etc/youyi/cert/267/cert.pem --key-file=/etc/youyi/cert/267/key.pem

  # chi V2Node API (khong co --node-type)
  curl -fsSL .../main/install.sh | bash -s -- install \
    --panel-url=https://panel.example.com --api-key=xxx \
    --node-id=122 --panel-type=v2node
EOF
}

need_root() { [[ ${EUID:-$(id -u)} -eq 0 ]] || die "Please run as root (sudo -i)."; }
have_cmd() { command -v "$1" >/dev/null 2>&1; }
require_cmd() { have_cmd "$1" || die "Missing required command: $1"; }

install_packages() {
    if have_cmd apk; then
        apk add --no-cache "$@"
    elif have_cmd apt-get; then
        apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y "$@"
    elif have_cmd dnf; then
        dnf install -y "$@"
    elif have_cmd yum; then
        yum install -y "$@"
    else
        return 1
    fi
}

ensure_base_tools() {
    if ! have_cmd curl; then
        log "curl is missing; installing it with the system package manager"
        install_packages curl ca-certificates \
            || die "curl is required. Install it first (apk add curl / apt install curl)."
    fi
    if ! have_cmd sha256sum; then
        log "sha256sum is missing; installing coreutils"
        install_packages coreutils || die "sha256sum is required (install coreutils)."
    fi
}

detect_arch() {
    case $(uname -m) in
        x86_64|amd64) ARCH="amd64" ;;
        aarch64|arm64) ARCH="arm64" ;;
        *) die "Unsupported architecture: $(uname -m) (x86_64 and aarch64 are supported)" ;;
    esac
}

normalize_panel_type() {
    local value
    value=$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')
    case "$value" in
        # auto: try the V2Node API first, fall back to per-protocol UniProxy
        v2board|auto) printf 'auto' ;;
        # classic per-protocol UniProxy API
        v2board-uniproxy|v2board-classic|uniproxy|classic) printf 'v2board' ;;
        # V2Node API only
        v2node|v2-node) printf 'v2node' ;;
        # older classic aliases
        xboard|v3board|v2-board|xiaov2board) printf 'v2board' ;;
        '') printf 'auto' ;;
        *) die "Unsupported --panel-type '$1' (v2board = auto, v2board-uniproxy = UniProxy only, v2node = V2Node only)" ;;
    esac
}

normalize_node_type() {
    local value
    value=$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')
    case "$value" in
        vless|vmess|trojan|shadowsocks|hysteria2|anytls|tuic|mieru) printf '%s' "$value" ;;
        ss) printf 'shadowsocks' ;;
        ss2022) printf 'shadowsocks' ;;
        hy2|hysteria) printf 'hysteria2' ;;
        *) die "Unsupported --node-type '$1' (vless, vmess, trojan, shadowsocks, hysteria2, tuic, anytls, mieru)" ;;
    esac
}

normalize_cert_mode() {
    local value
    value=$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')
    case "$value" in
        none|'') printf 'none' ;;
        file) printf 'file' ;;
        http|dns|acme)
            die "--cert-mode=$value is not supported yet; obtain the certificate with acme.sh/certbot and pass --cert-mode=file"
            ;;
        *) die "Unsupported --cert-mode '$1' (none, file)" ;;
    esac
}

# ---------------------------------------------------------------- arguments --
parse_args() {
    local arg value
    while (($#)); do
        arg=$1
        case "$arg" in
            -h|--help) usage; exit 0 ;;
            install|add|update|start|stop|restart|status|log|config|uninstall)
                [[ -z "$CMD" ]] || die "Only one command may be given."
                CMD=$arg; shift; continue ;;
            --purge) PURGE=1; shift; continue ;;
        esac

        case "$arg" in
            --*=*) value=${arg#*=}; arg=${arg%%=*} ;;
            --*)
                if [[ $# -ge 2 && $2 != --* ]]; then
                    value=$2; shift
                else
                    case "$arg" in
                        --force|--no-start|--dry-run|--beta|--self-signed|--allow-missing-cert|--purge|--multi)
                            value="" ;;
                        *) die "$arg needs a value." ;;
                    esac
                fi
                ;;
            -f)
                # `log -f`: pass through to journalctl.
                if [[ "$CMD" == "log" ]]; then LOG_ARGS+=("-f"); shift; continue; fi
                die "Unknown argument: $arg" ;;
            *)
                if [[ "$CMD" == "log" && "$arg" == -* ]]; then
                    LOG_ARGS+=("$arg"); shift; continue
                fi
                if [[ "$arg" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+$ && -z "$VERSION" ]]; then
                    VERSION=$arg; shift; continue
                fi
                die "Unknown argument: $arg (see --help)"
                ;;
        esac

        case "$arg" in
            --panel-url|--api-host|--url|--host) PANEL_URL=$value ;;
            --api-key|--panel-key|--token|--key) API_KEY=$value ;;
            --node-id|--node) NODE_ID=$value ;;
            --node-type|--type|--protocol) NODE_TYPE=$value ;;
            --panel-type|--panel) PANEL_TYPE=$value ;;
            --interface|--panel-interface)
                case "$(printf '%s' "$value" | tr '[:upper:]' '[:lower:]')" in
                    v2node) PANEL_TYPE=v2node ;;
                    v2board|v2board-uniproxy|uniproxy|classic) PANEL_TYPE=v2board-uniproxy ;;
                    auto) PANEL_TYPE=v2board ;;
                    *) die "--interface accepts v2node, v2board or auto (got '$value')" ;;
                esac
                ;;
            --cert-mode) CERT_MODE=$value ;;
            --cert-file) CERT_FILE=$value ;;
            --key-file) KEY_FILE=$value ;;
            --server-name|--sni) SERVER_NAME=$value ;;
            --listen|--listen-addr) LISTEN_ADDR=$value ;;
            --check-interval) CHECK_INTERVAL=$value ;;
            --submit-interval) SUBMIT_INTERVAL=$value ;;
            --set) EXTRA_SET+=("$value") ;;
            --version|--tag) VERSION=$value ;;
            --repo) REPO=$value ;;
            --mirror) MIRROR=$value ;;
            --download-url) DOWNLOAD_URL=$value ;;
            --local-binary) LOCAL_BINARY=$value ;;
            --force) FORCE=1 ;;
            --multi) MULTI=1 ;;
            --no-start) NO_START=1 ;;
            --dry-run) DRY_RUN=1 ;;
            --beta) BETA=1 ;;
            --self-signed) SELF_SIGNED=1 ;;
            --allow-missing-cert) ALLOW_MISSING_CERT=1 ;;
            *) die "Unknown option: $arg" ;;
        esac
        shift
    done

    if [[ -z "$CMD" ]]; then
        CMD="install"
    fi
    if [[ "$CMD" == "install" && -z "$PANEL_URL" && ! -f "$STATE_FILE" ]]; then
        usage
        exit 1
    fi
}

# ------------------------------------------------------------------- config --
yaml_string() {
    local value=${1//\\/\\\\}
    value=${value//\"/\\\"}
    printf '"%s"' "$value"
}

state_get() { # state_get FILE KEY
    local file=$1 key=$2 line
    [[ -f "$file" ]] || return 1
    while IFS= read -r line; do
        if [[ "$line" == "$key="* ]]; then
            printf '%s' "${line#"$key="}"
            return 0
        fi
    done <"$file"
    return 1
}

state_put() { # state_put FILE KEY VALUE
    local file=$1 key=$2 value=$3
    local tmp line found=0
    tmp=$(mktemp "${file}.XXXXXX")
    if [[ -f "$file" ]]; then
        while IFS= read -r line || [[ -n "$line" ]]; do
            if [[ "$line" == "$key="* ]]; then
                printf '%s=%s\n' "$key" "$value"
                found=1
            else
                printf '%s\n' "$line"
            fi
        done <"$file" >"$tmp"
    else
        : >"$tmp"
    fi
    if (( found == 0 )); then
        printf '%s=%s\n' "$key" "$value" >>"$tmp"
    fi
    install -m 0600 -o root -g root "$tmp" "$file"
    rm -f "$tmp"
}

node_lines() {
    [[ -f "$STATE_FILE" ]] || return 0
    grep '^node=' "$STATE_FILE" || true
}

node_ids_from_state() {
    local line id
    node_lines | while IFS= read -r line; do
        line=${line#node=}
        id=${line%%|*}
        [[ -n "$id" ]] && printf '%s\n' "$id"
    done
}

node_state() { # node_state ID -> prints the stored line
    local wanted=$1 line
    node_lines | while IFS= read -r line; do
        line=${line#node=}
        if [[ "${line%%|*}" == "$wanted" ]]; then
            printf '%s\n' "$line"
            return 0
        fi
    done
}

record_node() { # record_node ID IFACE TYPE CERTMODE CERTFILE KEYFILE
    local id=$1 iface=$2 type=$3 cert_mode=$4 cert_file=$5 key_file=$6
    local tmp line found=0
    tmp=$(mktemp "${STATE_FILE}.XXXXXX")
    [[ -f "$STATE_FILE" ]] && grep -v '^node=' "$STATE_FILE" >"$tmp" || true
    if [[ -f "$STATE_FILE" ]]; then
        while IFS= read -r line; do
            [[ "$line" == node=* ]] || continue
            line=${line#node=}
            if [[ "${line%%|*}" == "$id" ]]; then
                printf 'node=%s|%s|%s|%s|%s|%s\n' "$id" "$iface" "$type" "$cert_mode" "$cert_file" "$key_file" >>"$tmp"
                found=1
            else
                printf 'node=%s\n' "$line" >>"$tmp"
            fi
        done <"$STATE_FILE"
    fi
    if [[ $found -eq 0 ]]; then
        printf 'node=%s|%s|%s|%s|%s|%s\n' "$id" "$iface" "$type" "$cert_mode" "$cert_file" "$key_file" >>"$tmp"
    fi
    install -m 0600 -o root -g root "$tmp" "$STATE_FILE"
    rm -f "$tmp"
}

render_config() {
    local url key line id iface type cert_mode cert_file key_file
    url=$(state_get "$STATE_FILE" panel_url) || true
    key=$(state_get "$STATE_FILE" api_key) || true
    [[ -n "$url" && -n "$key" ]] || die "No panel is configured yet."

    printf '# Generated by install.sh v%s - keep chmod 640\n' "$SCRIPT_VERSION"
    printf 'schema_version: 2\n\nlogging:\n  level: info\n\nremote_configs:\n'
    while IFS= read -r line; do
        [[ -n "$line" ]] || continue
        line=${line#node=}
        IFS='|' read -r id iface type cert_mode cert_file key_file <<<"$line"
        printf '  node_%s:\n' "$id"
        printf '    interface: %s\n' "$iface"
        printf '    url: %s\n' "$(yaml_string "$url")"
        printf '    token: %s\n' "$(yaml_string "$key")"
        printf '    node_ids: [%s]\n' "$id"
        if [[ "$iface" == "v2board" ]]; then
            printf '    node_type: %s\n' "$type"
        elif [[ "$iface" == "auto" && -n "$type" ]]; then
            printf '    node_type: %s\n' "$type"
        fi
        if [[ "$cert_mode" == "file" ]]; then
            printf '    tls:\n'
            printf '      cert_file: %s\n' "$(yaml_string "$cert_file")"
            printf '      key_file: %s\n' "$(yaml_string "$key_file")"
        fi
        local extra value
        for extra in max_user_staleness pull_interval push_interval; do
            value=$(state_get "$STATE_FILE" "set_$extra") || continue
            if [[ "$iface" == "v2board" || "$extra" == "max_user_staleness" ]]; then
                printf '    %s: %s\n' "$extra" "$value"
            fi
        done
        printf '\n'
    done < <(node_lines)
}

write_config() {
    local tmp
    [[ -d "$CONF_DIR" ]] || install -d -m 0750 -o root -g "$SERVICE_USER" "$CONF_DIR"
    tmp=$(mktemp "$CONF_DIR/.config.yaml.XXXXXXXX")
    render_config >"$tmp"
    chown root:"$SERVICE_USER" "$tmp"
    chmod 0640 "$tmp"
    # Validate before publishing.
    if [[ -x "$CORE" ]]; then
        run_as_service "$CORE" check --config "$tmp" >/dev/null \
            || die "Generated configuration is invalid; nothing was changed."
    fi
    mv -f -- "$tmp" "$CONF_FILE"
    ok "Configuration written: $CONF_FILE"
}

run_as_service() {
    id "$SERVICE_USER" >/dev/null 2>&1 || { "$@"; return; }
    if have_cmd runuser; then
        runuser -u "$SERVICE_USER" -- "$@"
    elif have_cmd su; then
        su -s /bin/sh -c "$(printf '%q ' "$@")" "$SERVICE_USER"
    else
        "$@"
    fi
}

create_service_user() {
    id "$SERVICE_USER" >/dev/null 2>&1 && return 0
    if have_cmd useradd; then
        useradd --system --user-group --no-create-home \
            --shell /usr/sbin/nologin "$SERVICE_USER"
    elif have_cmd adduser; then
        # Alpine/BusyBox: no useradd, no --user-group.
        if have_cmd addgroup && ! grep -q "^$SERVICE_USER:" /etc/group 2>/dev/null; then
            addgroup -S "$SERVICE_USER"
        fi
        adduser -S -D -H -G "$SERVICE_USER" -s /sbin/nologin "$SERVICE_USER"
    else
        die "Cannot create the $SERVICE_USER user (need useradd or adduser)."
    fi
}

ensure_user_and_dirs() {
    if [[ ! -e "$CONF_FILE" && -e "${CONF_DIR}/youyi.yaml" ]]; then
        mv -f -- "${CONF_DIR}/youyi.yaml" "$CONF_FILE" || true
    fi
    create_service_user
    install -d -m 0750 -o root -g "$SERVICE_USER" "$CONF_DIR"
    install -d -m 0750 -o "$SERVICE_USER" -g "$SERVICE_USER" "$CERT_DIR"
    install -d -m 0750 -o "$SERVICE_USER" -g "$SERVICE_USER" "$CONF_DIR/.youyi-cache"
}

# ------------------------------------------------------------------ binary --
# Some VPS mount /tmp (or /var/tmp) with noexec; staging there makes the
# downloaded binary impossible to test. Pick the first writable directory that
# can actually execute a probe script.
make_work_dir() {
    local base probe
    for base in "${TMPDIR:-/tmp}" /tmp /var/tmp /root "$(dirname "$CORE")"; do
        [[ -n "$base" ]] || continue
        if [[ "$base" == "$(dirname "$CORE")" && ! -d "$base" ]]; then
            install -d -m 0755 "$base" 2>/dev/null || continue
        fi
        [[ -d "$base" && -w "$base" ]] || continue
        probe="$base/.youyi-exec-probe.$$"
        if printf '#!/bin/sh\nexit 0\n' >"$probe" 2>/dev/null \
            && chmod 700 "$probe" 2>/dev/null \
            && "$probe" >/dev/null 2>&1; then
            rm -f "$probe"
            WORK=$(mktemp -d "$base/.youyi-install.XXXXXX")
            return 0
        fi
        rm -f "$probe"
    done
    die "No directory allows executing files (checked TMPDIR, /tmp, /var/tmp, /root and $(dirname "$CORE"))."
}

is_elf() {
    local magic
    magic=$(head -c 4 "$1" 2>/dev/null | od -An -tx1 | tr -d ' \n')
    [[ "$magic" == 7f454c46 ]]
}

with_mirror() {
    local url=$1
    if [[ -n "$MIRROR" ]]; then
        printf '%s/%s' "${MIRROR%/}" "$url"
    else
        printf '%s' "$url"
    fi
}

resolve_repo() {
    REPO="${REPO:-$REPO_DEFAULT}"
    [[ "$REPO" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] \
        || die "Invalid --repo '$REPO' (expected OWNER/NAME)"
}

version_lt() { # version_lt A B  (x.y.z, no leading v)
    local IFS=.
    local -a a=($1) b=($2)
    local i
    for i in 0 1 2; do
        if ((10#${a[i]:-0} < 10#${b[i]:-0})); then return 0; fi
        if ((10#${a[i]:-0} > 10#${b[i]:-0})); then return 1; fi
    done
    return 1
}

resolve_latest_tag() {
    local effective
    effective=$(curl -fsSL --retry 2 --connect-timeout 10 -o /dev/null \
        -w '%{url_effective}' "$(with_mirror "https://github.com/$REPO/releases/latest")" 2>/dev/null) || return 1
    # Repositories tag releases either "1.2.3" or "v1.2.3"; accept both.
    [[ "$effective" =~ /tag/(v?[0-9]+\.[0-9]+\.[0-9]+)$ ]] || return 1
    printf '%s' "${BASH_REMATCH[1]}"
}

sha256_of() { sha256sum "$1" | awk '{print $1}'; }

verify_checksum() { # verify_checksum FILE EXPECTED
    local file=$1 expected=$2
    [[ -n "$expected" ]] || { warn "No checksum published for $(basename "$file"); continuing"; return 0; }
    [[ "$(sha256_of "$file")" == "$expected" ]] || die "SHA-256 mismatch for $(basename "$file")"
}

stage_asset() { # stage_asset URL SUMS_URL DEST
    local url=$1 sums_url=$2 dest=$3 expected=""
    curl -fsSL --retry 3 --connect-timeout 15 --max-time 60 "$(with_mirror "$sums_url")" -o "${dest}.sums" 2>/dev/null || true
    if [[ -s "${dest}.sums" ]]; then
        expected=$(awk -v name="$(basename "$url")" '$2 == name { print $1; exit }' "${dest}.sums")
    fi
    curl -fsSL --retry 3 --connect-timeout 15 --max-time 600 "$(with_mirror "$url")" -o "$dest" \
        || return 1
    if ! is_elf "$dest"; then
        die "$(basename "$url") is not a Linux executable (download returned $(head -c 32 "$dest" | tr -d '\0' | tr '\n' ' ')...).
  * the release asset may be missing or a proxy/portal returned an HTML page
  * try --mirror or --local-binary"
    fi
    verify_checksum "$dest" "$expected"
    chmod u+x "$dest"
}

check_binary() {
    local binary=$1 version rc=0
    version=$("$binary" --version 2>&1) || rc=$?
    if (( rc != 0 )); then
        die "The downloaded binary cannot run on this server (exit ${rc}: ${version:-no output}).
  * server      : $(uname -s) $(uname -m)
  * binary      : $(file -b "$binary" 2>/dev/null || echo 'file(1) unavailable')
  * staging dir : $(dirname "$binary")
  * if /tmp or /var/tmp is mounted noexec, re-run with: TMPDIR=/root bash install.sh ...
  * verify file : sha256sum $(basename "$binary")"
    fi
    [[ "$version" == youyi\ * ]] || die "Unexpected binary version string: $version"
    printf '%s' "$version"
}

stage_binary() {
    local base asset dest name
    dest="$WORK/youyi"
    if [[ -n "$LOCAL_BINARY" ]]; then
        [[ -f "$LOCAL_BINARY" ]] || die "Binary not found: $LOCAL_BINARY"
        cp -f "$LOCAL_BINARY" "$dest"
        chmod u+x "$dest"
        check_binary "$dest" >/dev/null
        printf '%s' "$dest"
        return 0
    fi
    asset="youyi-linux-${ARCH}"
    if [[ -n "$DOWNLOAD_URL" ]]; then
        curl -fsSL --retry 3 --max-time 600 "$DOWNLOAD_URL" -o "$dest" || die "Download failed: $DOWNLOAD_URL"
        chmod u+x "$dest"
        check_binary "$dest" >/dev/null
        printf '%s' "$dest"
        return 0
    fi

    resolve_repo
    name=$(basename "$asset")
    if (( ! BETA )); then
        TAG="${VERSION:-}"
        if [[ -z "$TAG" ]]; then
            TAG=$(resolve_latest_tag) || true
        fi
        if [[ -n "$TAG" && -z "$VERSION" ]] \
            && version_lt "${TAG#v}" "$SCRIPT_VERSION"; then
            warn "Latest release ${TAG} is older than installer v${SCRIPT_VERSION}; using dist/ binaries from main"
            TAG=""
        fi
        if [[ -n "$TAG" ]]; then
            # Try the tag as published first, then the alternate v-prefix.
            local candidates=("$TAG") tag
            case "$TAG" in
                v*) candidates+=("${TAG#v}") ;;
                *) candidates+=("v${TAG}") ;;
            esac
            for tag in "${candidates[@]}"; do
                base="https://github.com/$REPO/releases/download/$tag"
                log "Downloading $asset from release $tag"
                if stage_asset "$base/$asset" "$base/SHA256SUMS" "$dest"; then
                    check_binary "$dest" >/dev/null
                    printf '%s' "$dest"
                    return 0
                fi
            done
            warn "Release $TAG is unavailable; trying the prebuilt binaries under dist/ on main"
        fi
    fi

    base="https://raw.githubusercontent.com/$REPO/main/dist"
    log "Downloading $asset from $REPO/main/dist"
    if stage_asset "$base/$asset" "$base/SHA256SUMS" "$dest"; then
        check_binary "$dest" >/dev/null
        printf '%s' "$dest"
        return 0
    fi
    die "Could not download $asset.
  * check that the repository is public and has a release (or dist/$asset)
  * try --mirror=https://ghproxy.com on networks that cannot reach GitHub
  * or download the binary yourself and pass --local-binary=/path/to/youyi"
}

install_binary() {
    local staged=$1 version
    version=$(check_binary "$staged")
    install -d -m 0755 -o root -g root "$(dirname "$CORE")"
    install -m 0755 "$staged" "$CORE"
    write_management_wrapper
    ok "Installed $CORE ($version)"
}

write_management_wrapper() {
    local repo=${REPO:-$REPO_DEFAULT} mirror=${MIRROR:-}
    cat >"$WORK/youyi" <<WRAPPER
#!/usr/bin/env bash
# Youyi management entry point: local service commands, everything else goes
# to the proxy core. Works with systemd and OpenRC (Alpine).
set -euo pipefail
CORE="${CORE}"
CONF="${CONF_FILE}"
SERVICE="${SERVICE}"
REPO="\${YOUYI_REPO:-$repo}"
MIRROR="\${YOUYI_MIRROR:-$mirror}"
manager() {
  if [[ -d /run/systemd/system ]]; then printf 'systemd'
  elif command -v rc-service >/dev/null 2>&1; then printf 'openrc'
  else printf 'none'; fi
}
svc() {
  local action=\$1
  case "\$(manager)" in
    systemd) systemctl "\$action" "\$SERVICE" ;;
    openrc) rc-service "\$SERVICE" "\$action" ;;
    *) echo "No systemd/OpenRC detected; run: \$CORE run --config \$CONF" >&2; return 1 ;;
  esac
}
case "\${1:-}" in
  start|stop|restart)
    [[ \${EUID:-\$(id -u)} -eq 0 ]] || { echo "Please run as root." >&2; exit 1; }
    svc "\$1" ;;
  status)
    if [[ -x "\$CORE" ]]; then printf 'Binary : %s (%s)\n' "\$CORE" "\$("\$CORE" --version 2>/dev/null || echo unknown)"; fi
    [[ -f "\$CONF" ]] && printf 'Config : %s\n' "\$CONF"
    case "\$(manager)" in
      systemd) systemctl status "\$SERVICE" --no-pager -l || true ;;
      openrc) rc-service "\$SERVICE" status || true ;;
      *) ;;
    esac ;;
  log)
    shift
    case "\$(manager)" in
      systemd) exec journalctl -u "\$SERVICE" -n 200 "\$@" ;;
      openrc) exec tail -n 200 "\$@" /var/log/youyi.log ;;
      *) echo "No service manager detected." >&2; exit 1 ;;
    esac ;;
  config)
    [[ -f "\$CONF" ]] || { echo "No configuration at \$CONF" >&2; exit 1; }
    cat "\$CONF" ;;
  uninstall)
    [[ \${EUID:-\$(id -u)} -eq 0 ]] || { echo "Please run as root." >&2; exit 1; }
    svc stop >/dev/null 2>&1 || true
    case "\$(manager)" in
      systemd)
        systemctl disable "\$SERVICE" >/dev/null 2>&1 || true
        rm -f "/etc/systemd/system/\$SERVICE.service"
        systemctl daemon-reload || true ;;
      openrc)
        rc-update del "\$SERVICE" default >/dev/null 2>&1 || true
        rm -f "/etc/init.d/\$SERVICE" ;;
    esac
    rm -f "\$CORE"
    if [[ "\${2:-}" == "--purge" ]]; then
      rm -rf "\$(dirname "\$CONF")"
      userdel youyi 2>/dev/null || deluser youyi 2>/dev/null || true
      echo "Uninstalled and removed the configuration directory."
    else
      echo "Uninstalled. Configuration kept in \$(dirname "\$CONF") (add --purge to remove it)."
    fi
    rm -f "\$0" ;;
  install|add|update)
    extra=(--repo="\$REPO")
    if [[ -n "\$MIRROR" ]]; then extra+=(--mirror="\$MIRROR"); fi
    if [[ -f "${INSTALLER}" ]]; then
      exec bash "${INSTALLER}" "\${extra[@]}" "\$@"
    fi
    script=\$(mktemp)
    url="https://raw.githubusercontent.com/\$REPO/main/install.sh"
    if [[ -n "\$MIRROR" ]]; then url="\${MIRROR%/}/\$url"; fi
    curl -fsSL --retry 2 --connect-timeout 5 --max-time 60 "\$url" -o "\$script" \
      || { echo "Could not download install.sh from \$REPO" >&2; exit 1; }
    exec bash "\$script" "\${extra[@]}" "\$@" ;;
  --help|-h)
    printf 'Usage: youyi run --config FILE | check --config FILE\n'
    printf '       youyi start|stop|restart|status|log|config|uninstall [--purge]\n'
    printf '       youyi install|add|update [installer options]\n' ;;
  *)
    exec "\$CORE" "\$@" ;;
esac
WRAPPER
    install -m 0755 -o root -g root "$WORK/youyi" "$BIN"
    if [[ -f "${BASH_SOURCE[0]:-}" && "${BASH_SOURCE[0]}" != "bash" ]]; then
        install -m 0755 -o root -g root "${BASH_SOURCE[0]}" "$INSTALLER" 2>/dev/null || true
    fi
    if [[ ! -s "$INSTALLER" ]]; then
        # Keep a copy for `youyi update` / `youyi add` without re-downloading.
        curl -fsSL --retry 1 --connect-timeout 5 --max-time 15 \
            "$(with_mirror "https://raw.githubusercontent.com/$repo/main/install.sh")" \
            -o "$INSTALLER" 2>/dev/null || true
    fi
}
# --------------------------------------------------------------- cert files --
certificate_preflight() {
    local node_state_line id iface type mode cert key
    # Nodes that use TLS need a place for the files even on `add`.
    install -d -m 0750 -o root -g "$SERVICE_USER" "$CERT_DIR" 2>/dev/null || true
    while IFS= read -r node_state_line; do
        node_state_line=${node_state_line#node=}
        IFS='|' read -r id iface type mode cert key <<<"$node_state_line"
        [[ "$mode" == "file" ]] || continue
        # Create the per-node certificate directory too, so the files can be
        # dropped in after the first (failing) run.
        install -d -m 0750 -o root -g "$SERVICE_USER" \
            "$(dirname "$cert")" "$(dirname "$key")" 2>/dev/null || true
        if [[ -f "$cert" && -f "$key" ]] && id "$SERVICE_USER" >/dev/null 2>&1; then
            if ! run_as_service test -r "$cert" 2>/dev/null \
                || ! run_as_service test -r "$key" 2>/dev/null; then
                die "Certificate files are not readable by user $SERVICE_USER: $cert / $key
  * copy them into ${CERT_DIR} and fix ownership:
      install -m 0640 -o root -g $SERVICE_USER $cert ${CERT_DIR}/cert.pem
      install -m 0600 -o root -g $SERVICE_USER $key  ${CERT_DIR}/key.pem
  * then re-run with --cert-file=${CERT_DIR}/cert.pem --key-file=${CERT_DIR}/key.pem"
            fi
        fi
        if [[ ! -f "$cert" || ! -f "$key" ]]; then
            if (( SELF_SIGNED )); then
                generate_self_signed "${SERVER_NAME:-youyi.local}" "$cert" "$key"
            elif (( ALLOW_MISSING_CERT )); then
                warn "Certificate files missing for node $id: $cert / $key"
            else
                die "Certificate files missing: $cert / $key
  * the directory ${CERT_DIR} has been created for you
  * copy the certificate and key there, for example:
      install -m 0640 -o root -g $SERVICE_USER /path/cert.pem $cert
      install -m 0600 -o root -g $SERVICE_USER /path/key.pem  $key
  * or add --self-signed to generate a self-signed pair now
  * or add --allow-missing-cert to install anyway"
            fi
        fi
    done < <(node_lines)
}

generate_self_signed() {
    local name=$1 cert=$2 key=$3
    require_cmd openssl
    mkdir -p "$(dirname "$cert")" "$(dirname "$key")"
    log "Generating a 3650-day self-signed certificate for ${name}"
    openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
        -keyout "$key" -out "$cert" -subj "/CN=${name}" \
        -addext "subjectAltName=DNS:${name}" >/dev/null 2>&1
    chmod 0640 "$cert"; chmod 0600 "$key"
    chown "root:$SERVICE_USER" "$cert" "$key"
}

# ------------------------------------------------------------------ systemd --
service_manager() {
    if [[ -d /run/systemd/system ]]; then
        printf 'systemd'
    elif command -v rc-service >/dev/null 2>&1; then
        printf 'openrc'
    else
        printf 'none'
    fi
}

write_unit() {
    cat >"$WORK/youyi.service" <<'UNIT'
[Unit]
Description=Youyi proxy core
Wants=network-online.target
After=network-online.target

[Service]
Type=exec
User=youyi
Group=youyi
WorkingDirectory=/etc/youyi
ExecStart=/usr/local/lib/youyi/youyi run --config /etc/youyi/config.yaml
Restart=always
RestartSec=3s
LimitNOFILE=1048576
AmbientCapabilities=CAP_NET_BIND_SERVICE
CapabilityBoundingSet=CAP_NET_BIND_SERVICE
NoNewPrivileges=yes

[Install]
WantedBy=multi-user.target
UNIT
    install -m 0644 "$WORK/youyi.service" "$UNIT"
    systemctl daemon-reload
    systemctl enable "$SERVICE" >/dev/null 2>&1 || true
}

write_openrc() {
    cat >"/etc/init.d/$SERVICE" <<'OPENRC'
#!/sbin/openrc-run
name="youyi"
description="Youyi proxy core"
command="/usr/local/bin/youyi"
command_args="run --config /etc/youyi/config.yaml"
command_user="youyi:youyi"
command_background=true
pidfile="/run/youyi.pid"
output_log="/var/log/youyi.log"
error_log="/var/log/youyi.err"
OPENRC
    chmod 0755 "/etc/init.d/$SERVICE"
    rc-update add "$SERVICE" default >/dev/null 2>&1 || true
}

service_do() {
    local action=$1
    case "$(service_manager)" in
        systemd) systemctl "$action" "$SERVICE" ;;
        openrc) rc-service "$SERVICE" "$action" ;;
        *) warn "No service manager detected; run: $BIN run --config $CONF_FILE" ;;
    esac
}

service_active() {
    case "$(service_manager)" in
        systemd) systemctl is-active --quiet "$SERVICE" ;;
        openrc) rc-service "$SERVICE" status >/dev/null 2>&1 ;;
        *) return 1 ;;
    esac
}

restart_service() {
    if service_active; then
        service_do restart
    else
        service_do start
    fi
}

# ---------------------------------------------------------------- commands --
normalize_panel_url() {
    local url=${1:-}
    while [[ "$url" == */ ]]; do url=${url%/}; done
    printf '%s' "$url"
}

validate_common() {
    [[ -n "$PANEL_URL" ]] || die "--api-host/--panel-url is required."
    [[ -n "$API_KEY" ]] || die "--api-key is required."
    [[ -n "$NODE_ID" ]] || die "--node-id is required."
    [[ "$NODE_ID" =~ ^[1-9][0-9]*(,[1-9][0-9]*)*$ ]] \
        || die "--node-id must be a positive integer (or comma separated list)."
    PANEL_URL=$(normalize_panel_url "$PANEL_URL")
    [[ "$PANEL_URL" =~ ^https://[^[:space:]]+$ || "$PANEL_URL" =~ ^http://(127\.0\.0\.1|localhost)(:[0-9]+)?$ ]] \
        || die "The panel URL must start with https:// (localhost http:// is allowed for testing)."
    [[ "$PANEL_URL" != *[[:cntrl:]]* && "$API_KEY" != *[[:cntrl:]]* ]] \
        || die "The panel URL and token must not contain control characters."
    if [[ -z "${PANEL_TYPE:-}" ]]; then
        if [[ -n "$NODE_TYPE" ]]; then PANEL_TYPE=v2board-uniproxy; else PANEL_TYPE=v2node; fi
    fi
    PANEL_TYPE=$(normalize_panel_type "$PANEL_TYPE")
    CERT_MODE=$(normalize_cert_mode "${CERT_MODE:-none}")
    case "$PANEL_TYPE" in
        v2board)
            [[ -n "$NODE_TYPE" ]] || die "--node-type is required for --interface=v2board (vless, vmess, trojan, ...)."
            NODE_TYPE=$(normalize_node_type "$NODE_TYPE")
            ;;
        auto)
            if [[ -n "$NODE_TYPE" ]]; then
                NODE_TYPE=$(normalize_node_type "$NODE_TYPE")
            fi
            ;;
        v2node)
            if [[ -n "$NODE_TYPE" ]]; then
                warn "--node-type is ignored for the v2node interface (the panel sends the protocol)."
                NODE_TYPE=""
            fi
            ;;
    esac
    if [[ "$CERT_MODE" == "file" ]]; then
        CERT_FILE=${CERT_FILE:-"$CERT_DIR/cert.pem"}
        KEY_FILE=${KEY_FILE:-"$CERT_DIR/key.pem"}
    fi
    if [[ -n "$CHECK_INTERVAL" && ! "$CHECK_INTERVAL" =~ ^[0-9]+$ ]]; then
        die "--check-interval must be a number of seconds."
    fi
    if [[ -n "$SUBMIT_INTERVAL" && ! "$SUBMIT_INTERVAL" =~ ^[0-9]+$ ]]; then
        die "--submit-interval must be a number of seconds."
    fi
    if [[ -n "$VERSION" && ! "$VERSION" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
        die "--version must look like v1.0.0."
    fi
    if [[ -n "$LISTEN_ADDR" ]]; then
        warn "--listen is ignored: the panel controls the node port (use the panel to change it)."
    fi
    if [[ -n "$CHECK_INTERVAL" ]]; then
        EXTRA_SET+=("pull_interval=$CHECK_INTERVAL")
    fi
    if [[ -n "$SUBMIT_INTERVAL" ]]; then
        EXTRA_SET+=("push_interval=$SUBMIT_INTERVAL")
    fi
    local pair key value
    for pair in ${EXTRA_SET[@]+"${EXTRA_SET[@]}"}; do
        [[ "$pair" == *=* ]] || die "--set expects KEY=VALUE, got '$pair'."
        key=${pair%%=*}; value=${pair#*=}
        case "$key" in
            max_user_staleness) ;;
            pull_interval|push_interval)
                [[ "$value" =~ ^[0-9]+$ ]] || die "--set $key expects seconds."
                (( value >= 10 && value <= 86400 )) || die "--set $key must be between 10 and 86400."
                ;;
            *) die "Unsupported --set key '$key' (max_user_staleness, pull_interval, push_interval)." ;;
        esac
        [[ "$value" != *[[:space:]]* ]] || die "--set $key must not contain whitespace."
        SET_PAIRS+=("$key=$value")
    done
}

cmd_install() {
    if [[ -z "$PANEL_URL" ]]; then PANEL_URL=$(state_get "$STATE_FILE" panel_url || true); fi
    if [[ -z "$API_KEY" ]]; then API_KEY=$(state_get "$STATE_FILE" api_key || true); fi
    validate_common
    need_root
    local manager staged ids id
    manager=$(service_manager)
    [[ "$manager" != none ]] || die "systemd or OpenRC is required."
    ensure_base_tools
    require_cmd id
    detect_arch
    resolve_repo
    ensure_user_and_dirs
    make_work_dir
    trap 'rm -rf -- "$WORK"' EXIT

    if [[ -z "$(state_get "$STATE_FILE" panel_url || true)" ]]; then
        state_put "$STATE_FILE" panel_url "$PANEL_URL"
        state_put "$STATE_FILE" api_key "$API_KEY"
    else
        local existing_url existing_key
        existing_url=$(state_get "$STATE_FILE" panel_url || true)
        existing_key=$(state_get "$STATE_FILE" api_key || true)
        if [[ "$existing_url" != "$PANEL_URL" || "$existing_key" != "$API_KEY" ]]; then
            [[ $FORCE -eq 1 ]] || warn "Updating the panel URL/token for every configured node."
            state_put "$STATE_FILE" panel_url "$PANEL_URL"
            state_put "$STATE_FILE" api_key "$API_KEY"
        fi
    fi

    local set_pair
    for set_pair in ${SET_PAIRS[@]+"${SET_PAIRS[@]}"}; do
        state_put "$STATE_FILE" "set_${set_pair%%=*}" "${set_pair#*=}"
    done

    IFS=',' read -r -a ids <<<"$NODE_ID"
    for id in "${ids[@]}"; do
        if [[ -n "$(node_state "$id" || true)" ]] && (( FORCE == 0 )); then
            log "Node $id is already configured; updating it in place."
        fi
        record_node "$id" "$PANEL_TYPE" "$NODE_TYPE" "$CERT_MODE" "$CERT_FILE" "$KEY_FILE"
    done
    certificate_preflight

    staged=$(stage_binary)
    install_binary "$staged"
    write_config

    case "$manager" in
        systemd) write_unit ;;
        openrc) write_openrc ;;
    esac

    if (( NO_START )); then
        ok "Installed. Start it with: youyi start"
    else
        restart_service
        sleep 1
        if service_active; then
            ok "Youyi is running (node ${NODE_ID}, ${PANEL_TYPE} panel)"
        else
            warn "The service did not stay up; check: youyi log"
        fi
    fi
    printf '\n'
    ok "Panel : $PANEL_URL"
    ok "Node  : $NODE_ID (${NODE_TYPE:-auto})"
    ok "Config: $CONF_FILE"
    printf '  youyi status | youyi log -f | youyi config\n'
}

cmd_add() {
    [[ -f "$STATE_FILE" ]] || die "No installation found ($CONF_FILE). Run: bash install.sh install ..."
    local stored_url
    stored_url=$(state_get "$STATE_FILE" panel_url || true)
    PANEL_URL=$(normalize_panel_url "$PANEL_URL")
    if [[ -n "$PANEL_URL" && "$PANEL_URL" != "$(normalize_panel_url "$stored_url")" ]]; then
        die "add keeps the existing panel ($stored_url). Use install to change the panel."
    fi
    PANEL_URL=${PANEL_URL:-$stored_url}
    if [[ -z "$API_KEY" ]]; then API_KEY=$(state_get "$STATE_FILE" api_key || true); fi
    validate_common
    need_root
    state_put "$STATE_FILE" api_key "$API_KEY"
    local id manager staged
    manager=$(service_manager)
    [[ "$manager" != none ]] || die "systemd or OpenRC is required."
    ensure_base_tools
    require_cmd id
    detect_arch
    resolve_repo
    make_work_dir
    trap 'rm -rf -- "$WORK"' EXIT
    id=${NODE_ID%%,*}
    [[ "$NODE_ID" != *,* ]] || die "add accepts one --node-id."
    if [[ -n "$(node_state "$id" || true)" ]] && (( FORCE == 0 )); then
        die "Node $id is already configured (use --force to replace it)."
    fi
    record_node "$id" "$PANEL_TYPE" "$NODE_TYPE" "$CERT_MODE" "$CERT_FILE" "$KEY_FILE"
    certificate_preflight
    if [[ -n "$LOCAL_BINARY" || -n "$DOWNLOAD_URL" || -n "$VERSION" ]] || (( BETA )); then
        staged=$(stage_binary)
        install_binary "$staged"
    else
        [[ -x "$CORE" ]] || die "No installed binary at $CORE; run install first."
        log "Using the installed binary at $CORE"
    fi
    write_config
    if (( NO_START == 0 )); then restart_service; fi
    ok "Node $id added ($PANEL_TYPE${NODE_TYPE:+/$NODE_TYPE})."
}

cmd_update() {
    need_root
    local manager staged
    manager=$(service_manager)
    [[ "$manager" != none ]] || die "systemd or OpenRC is required."
    ensure_base_tools
    detect_arch
    resolve_repo
    make_work_dir
    trap 'rm -rf -- "$WORK"' EXIT
    staged=$(stage_binary)
    install_binary "$staged"
    if (( NO_START == 0 )); then restart_service; fi
}

cmd_start()   { need_root; service_do start;   ok "started"; }
cmd_stop()    { need_root; service_do stop;    ok "stopped"; }
cmd_restart() { need_root; service_do restart; ok "restarted"; }

cmd_status() {
    local manager
    manager=$(service_manager)
    printf 'Config : %s\n' "$CONF_FILE"
    if [[ -f "$CONF_FILE" ]]; then
        printf 'Nodes  : %s\n' "$(node_ids_from_state | paste -sd, -)"
        printf 'Panel  : %s\n' "$(state_get "$STATE_FILE" panel_url || echo unknown)"
    else
        printf 'Nodes  : not installed\n'
    fi
    if [[ -x "$BIN" ]]; then
        printf 'Binary : %s (%s)\n' "$BIN" "$("$BIN" --version 2>/dev/null || echo unknown)"
    fi
    case "$manager" in
        systemd) systemctl status "$SERVICE" --no-pager -l || true ;;
        openrc) rc-service "$SERVICE" status || true ;;
        *) warn "No service manager detected." ;;
    esac
}

cmd_log() {
    case "$(service_manager)" in
        systemd) exec journalctl -u "$SERVICE" -n 200 ${LOG_ARGS[@]+"${LOG_ARGS[@]}"} ;;
        openrc) exec tail -n 200 -f /var/log/youyi.log ;;
        *) die "No service manager detected." ;;
    esac
}

cmd_config() {
    [[ -f "$CONF_FILE" ]] || die "No configuration found ($CONF_FILE)."
    cat "$CONF_FILE"
}

cmd_uninstall() {
    need_root
    local manager
    manager=$(service_manager)
    case "$manager" in
        systemd)
            systemctl stop "$SERVICE" >/dev/null 2>&1 || true
            systemctl disable "$SERVICE" >/dev/null 2>&1 || true
            rm -f "$UNIT"
            systemctl daemon-reload || true
            ;;
        openrc)
            rc-service "$SERVICE" stop >/dev/null 2>&1 || true
            rc-update del "$SERVICE" default >/dev/null 2>&1 || true
            rm -f "/etc/init.d/$SERVICE"
            ;;
    esac
    rm -f "$BIN" "$CORE"
    if (( PURGE )); then
        rm -rf "$CONF_DIR"
        userdel "$SERVICE_USER" 2>/dev/null || true
        rm -rf "$(dirname "$CORE")"
        ok "Uninstalled and removed $CONF_DIR"
    else
        ok "Uninstalled. Configuration kept in $CONF_DIR (use --purge to remove it)."
    fi
}

# --------------------------------------------------------------------- test --
cmd_dry_run() {
    if [[ -z "$PANEL_URL" ]]; then PANEL_URL=$(state_get "$STATE_FILE" panel_url || true); fi
    if [[ -z "$API_KEY" ]]; then API_KEY=$(state_get "$STATE_FILE" api_key || true); fi
    validate_common
    detect_arch
    make_work_dir
    trap 'rm -rf -- "$WORK"' EXIT
    # Render from a throwaway state file so --dry-run never touches /etc.
    local keep_state=$STATE_FILE keep_conf=$CONF_FILE keep_bin=$BIN
    STATE_FILE="$WORK/nodes.conf"
    CONF_FILE="$WORK/config.yaml"
    BIN="$WORK/youyi"
    printf 'panel_url=%s\napi_key=%s\n' "$PANEL_URL" "$API_KEY" >"$STATE_FILE"
    local id
    IFS=',' read -r -a NODE_IDS <<<"$NODE_ID"
    for id in "${NODE_IDS[@]}"; do
        printf 'node=%s|%s|%s|%s|%s|%s\n' \
            "$id" "$PANEL_TYPE" "$NODE_TYPE" "$CERT_MODE" "$CERT_FILE" "$KEY_FILE" >>"$STATE_FILE"
    done
    local pair
    for pair in ${SET_PAIRS[@]+"${SET_PAIRS[@]}"}; do
        printf 'set_%s=%s\n' "${pair%%=*}" "${pair#*=}" >>"$STATE_FILE"
    done
    render_config
    STATE_FILE=$keep_state; CONF_FILE=$keep_conf; BIN=$keep_bin
}

main() {
    parse_args "$@"
    case "$CMD" in
        install|add|update) log "Youyi installer v${SCRIPT_VERSION} (${CMD})" ;;
    esac
    case "$CMD" in
        install)
            if (( DRY_RUN )); then cmd_dry_run; else cmd_install; fi ;;
        add) cmd_add ;;
        update) cmd_update ;;
        start) cmd_start ;;
        stop) cmd_stop ;;
        restart) cmd_restart ;;
        status) cmd_status ;;
        log) cmd_log "${LOG_ARGS[@]}" ;;
        config) cmd_config ;;
        uninstall) cmd_uninstall ;;
        *) die "Unknown command: $CMD" ;;
    esac
}

# Run main when executed directly or piped through `bash -s` (where
# BASH_SOURCE is unset). Only a real `source install.sh` skips it so tests can
# reuse the helper functions without installing anything.
if [[ -z "${BASH_SOURCE[0]:-}" || "${BASH_SOURCE[0]}" == "$0" ]]; then
    main "$@"
fi

# Runs as root inside a server, at every start: web.sh on|off <address:port>
set -eu
mode=$1
listen=$2
units=/etc/systemd/system
manager=/etc/systemd/system.conf.d/green-server.conf
apt=/etc/apt/apt.conf.d/95green-server

sed -i '/_proxy=/Id' /etc/environment

# Docker hands these settings to containers and builds. Other settings are kept.
docker_proxy() {
    python3 - "$1" <<'PY'
import json, os, pwd, sys
for user in ("root", "ubuntu"):
    entry = pwd.getpwnam(user)
    folder = os.path.join(entry.pw_dir, ".docker")
    path = os.path.join(folder, "config.json")
    try:
        with open(path) as file:
            data = json.load(file)
    except FileNotFoundError:
        data = {}
    if sys.argv[1]:
        web = sys.argv[1]
        data.setdefault("proxies", {})["default"] = {
            "httpProxy": web, "httpsProxy": web, "noProxy": os.environ["DIRECT"]}
    elif "default" in data.get("proxies", {}):
        del data["proxies"]["default"]
    else:
        continue
    os.makedirs(folder, mode=0o700, exist_ok=True)
    with open(path, "w") as file:
        json.dump(data, file, indent=2)
    os.chown(folder, entry.pw_uid, entry.pw_gid)
    os.chown(path, entry.pw_uid, entry.pw_gid)
PY
}

if [ "$mode" = off ]; then
    docker_proxy ""
    if [ -e "$manager" ]; then
        systemctl disable --now green-web.socket green-web-address.service 2>/dev/null || true
        rm -f "$manager" "$apt" "$units"/green-web.socket "$units"/green-web.service \
            "$units"/green-web-address.service
        systemctl daemon-reexec
    fi
    exit 0
fi

web=http://$listen
export DIRECT=localhost,127.0.0.0/8,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,.svc,.cluster.local
pairs="http_proxy=$web https_proxy=$web no_proxy=$DIRECT HTTP_PROXY=$web HTTPS_PROXY=$web NO_PROXY=$DIRECT"
printf '%s\n' $pairs >> /etc/environment
docker_proxy "$web"

new=$(mktemp -d)
cat > "$new/green-web-address.service" <<UNIT
[Unit]
Description=Green Server web access address
[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/sbin/ip address replace ${listen%:*}/32 dev lo
[Install]
WantedBy=multi-user.target
UNIT
cat > "$new/green-web.socket" <<UNIT
[Unit]
Description=Green Server web access
[Socket]
ListenStream=$listen
FreeBind=yes
[Install]
WantedBy=sockets.target
UNIT
cat > "$new/green-web.service" <<UNIT
[Unit]
Description=Green Server web access
[Service]
ExecStart=/usr/lib/systemd/systemd-socket-proxyd --connections-max=1024 127.0.0.1:${listen#*:}
DynamicUser=yes
UNIT
printf '[Manager]\nDefaultEnvironment=%s\n' "$pairs" > "$new/manager"
printf 'Acquire::http::Proxy "%s";\nAcquire::https::Proxy "%s";\n' \
    "$web" "$web" > "$new/apt"

mkdir -p "${manager%/*}"
if ! cmp -s "$new/manager" "$manager"; then
    install -m 644 "$new"/green-web* "$units"/
    install -m 644 "$new/manager" "$manager"
    systemctl daemon-reexec
fi
install -m 644 "$new/apt" "$apt"
rm -rf "$new"
systemctl enable --now green-web-address.service green-web.socket 2>/dev/null

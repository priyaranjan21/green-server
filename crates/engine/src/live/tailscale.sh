# Runs as root inside a server while one port is public. It ends when Green Server
# lets go of its input, and takes the tunnel with it. With "out" as the port, it
# signs the server out instead.
# tailscale.sh <archive> <port|out> <web port> <server name>
set -eu
exec 3<&0 </dev/null >&2
archive=$1 port=$2 web=$3 name=$4
user=green-tailscale
folder=/var/lib/green-server/tailscale
programs=${archive%.tgz}

id "$user" >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin "$user"
install -d -m 700 -o "$user" -g "$user" "$folder"
exec 9>"$folder.lock"
patience=0
[ "$port" = out ] && patience=15
if ! flock -w "$patience" 9; then
    echo 'This server already has a Tailscale link. Take that one offline first.'
    exit 1
fi
if [ ! -d "$programs" ]; then
    rm -rf "$programs.part"
    mkdir "$programs.part"
    tar -xzf "$archive" -C "$programs.part" --strip-components=1 --no-same-owner
    mv "$programs.part" "$programs"
fi

# The program has its own user, so it has no rights in the server, and other
# programs cannot read its identity. It adds no network route to the server.
as_user() {
    exec env -i PATH=/usr/bin:/bin HOME="$folder" \
        HTTPS_PROXY="http://127.0.0.1:$web" HTTP_PROXY="http://127.0.0.1:$web" \
        setpriv --reuid="$user" --regid="$user" --clear-groups --no-new-privs "$@" 9>&- 3<&-
}
client() {
    (as_user "$programs/tailscale" --socket="$folder/socket" "$@")
}

trap 'kill -KILL $(jobs -p) 2>/dev/null; pkill -KILL -u "$user" || true' EXIT
rm -f "$folder/socket"
(as_user "$programs/tailscaled" --tun=userspace-networking --statedir="$folder" \
    --socket="$folder/socket" --port=0) >"$folder.log" 2>&1 &
(
    for _ in $(seq 1 100); do
        [ -S "$folder/socket" ] && break
        sleep 0.1
    done
    if [ "$port" = out ]; then
        # Without an identity there is nothing to sign out.
        if [ -s "$folder/tailscaled.state" ]; then
            for _ in 1 2 3 4 5; do
                client status --json --peers=false | grep -q '"BackendState": "NoState"' || break
                sleep 1
            done
            (as_user timeout 45 "$programs/tailscale" --socket="$folder/socket" logout)
        fi
        echo 'Signed out.'
        exit 0
    fi
    client up --json --hostname="$name" --accept-dns=false --accept-routes=false --timeout=15m
    client funnel --yes --https=443 "http://127.0.0.1:$port"
) &
steps=$!
cat <&3 >/dev/null 2>&1 &
ended=
# Only the steps above can finish a sign-out. A closed input must not count.
if wait -n -p ended && [ "$port" = out ] && [ "$ended" = "$steps" ]; then
    pkill -KILL -u "$user" || true
    rm -rf "$folder"
    exit 0
fi
tail -n 3 "$folder.log"

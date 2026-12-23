# Runs as root inside a server while one port is public. It ends when Green Server
# lets go of its input, and takes the tunnel with it.
# cloudflare.sh <program> <port> <edge port> <address service port> <web port> <allowed mail> <tunnel> \
#     <port for https.py> <https.py> <address>
# With a tunnel id, the first line of input is the key of that tunnel.
set -eu
program=$1 port=$2 edge=$3 service=$4 web=$5 mail=${6-} named=${7-} own=${8-} code=${9-} address=${10-}

# An empty file, so that settings of another tunnel in this server have no effect.
settings=${program%/*}/empty.yml
echo '{}' > "$settings"

exec 3<&0
key=
guard=
read -r -t 20 key <&3 || true
set -- tunnel --config "$settings" --no-autoupdate --no-prechecks \
    --protocol http2 --edge "127.0.0.1:$edge" --metrics 127.0.0.1:0 \
    --management-diagnostics=false
if [ -n "$named" ]; then
    # Sends visitors from http to https. It has no rights in the server either.
    env -i PATH=/usr/bin:/bin setpriv --reuid=65534 --regid=65534 --clear-groups --no-new-privs \
        python3 -I -c "$code" "$own" "$port" "$address" </dev/null 3<&- &
    guard=$!
    set -- "$@" run --url "http://127.0.0.1:$own" "$named"
else
    set -- "$@" --url "http://127.0.0.1:$port" --quick-service "http://127.0.0.1:$service"
    if [ -n "$mail" ]; then
        set -- "$@" "--allowed-mail=$mail"
    fi
fi

# The tunnel program runs without any rights in the server.
# Exported, not written in the command, so that other programs cannot see the key.
(
    unset $(compgen -e)
    export PATH=/usr/bin:/bin HOME=/nonexistent HTTPS_PROXY="http://127.0.0.1:$web"
    if [ -n "$named" ]; then
        export TUNNEL_CRED_CONTENTS="$key"
    fi
    exec setpriv --reuid=65534 --regid=65534 --clear-groups --no-new-privs "$program" "$@"
) </dev/null 3<&- &
tunnel=$!
cat <&3 >/dev/null 2>&1 &
input=$!
trap 'kill -KILL $tunnel $input $guard 2>/dev/null' EXIT
wait -n || true

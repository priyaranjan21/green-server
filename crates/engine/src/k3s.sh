# Runs as root inside a server: installs Kubernetes and waits until it works.
set -eu

# Kubernetes needs a default route, and an isolated server has none. This one leads
# to QEMU, which refuses everything at once, so the server stays isolated.
link=$(ip -o -4 address show | awk '$4 ~ /^10\.0\.2\./ { print $2; exit }')
folder=/etc/systemd/network/10-netplan-$link.network.d
[ -e "/run/systemd/network/10-netplan-$link.network" ]
mkdir -p "$folder"
printf '[Route]\nGateway=10.0.2.2\nMetric=4096\n' > "$folder/green-server.conf"
networkctl reload
networkctl reconfigure "$link"
for i in $(seq 1 30); do
    ip route show default | grep -q . && break
    sleep 1
done

# The official installer checks the program's SHA-256. The settings file is readable
# so that kubectl works without a password for the login user.
mkdir -p /etc/rancher/k3s
[ -e /etc/rancher/k3s/config.yaml ] || echo 'write-kubeconfig-mode: "0644"' > /etc/rancher/k3s/config.yaml
curl -fsSL https://get.k3s.io -o /tmp/k3s.sh
INSTALL_K3S_CHANNEL=stable sh /tmp/k3s.sh
rm /tmp/k3s.sh
for i in $(seq 1 90); do
    if k3s kubectl wait --for=condition=Ready node --all --timeout=5s >/dev/null 2>&1; then
        exit 0
    fi
    sleep 2
done
echo 'the Kubernetes node did not become ready' >&2
exit 1

# Security

## Report a fault

Please don't open a public issue. On this repository's **Security** tab, press **Report a vulnerability**. Only the maintainers can read it. Say which version you use and how to repeat the fault.

Only the newest release gets fixes.

## What Green Server protects

- Each server is a virtual machine. It has no direct network route to your computer or home network. Web access is off unless you turn it on, and then goes through a filter in the app that refuses private addresses.
- Ports open on `127.0.0.1` only. Nothing is public until you press **Go live** and accept the tunnel company's terms.
- QEMU, `cloudflared` and Tailscale are checked against SHA-256 values written in this code. Ubuntu images are checked against the list that Ubuntu publishes.
- Account keys are encrypted for your Windows user with Windows' own DPAPI.
- The window loads only its own files and can call only a fixed list of commands.

## What it does not protect

Nobody independent has reviewed the security yet. Treat the list above as what the code is made to do.

- An app you put online can be attacked like any other website. Everything in that server is then at risk. Keep important data elsewhere, and make backups.
- The company that carries a public link can read what passes through it.
- Other programs that run as your Windows user can read your servers' disks.
- The option that runs QEMU with fewer rights is experimental and off by default.
- Docker images, npm and Python packages and the k3s install script come from their makers. Green Server does not check them.

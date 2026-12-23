# Privacy in Green Server

Last changed: 23 December 2026, for version 0.3.

Green Server runs on your own computer. It has no account of its own, no ads and no tracking. The app sends nothing about you or your servers to the people who make it.

## What stays on your computer

- Your servers, with their apps, files and databases.
- Settings, schedules and logs. Logs can hold server names, app names, port numbers and error messages.
- The key that logs in to each server.
- Backups, in the folder you choose. Backups are not encrypted. Anyone who can open that folder can read what is in the server. If the folder is synced to an online drive, that company gets a copy.

Servers, settings, logs and keys are in the folder LocalServer inside your Windows user's local app data. The app also keeps a few settings of its own window in folders called app.localserver.desktop in your app data.

## What the app downloads

These downloads happen when you ask for them. Each website sees your internet address, as with any download.

- QEMU, the program that runs the servers, from repo.msys2.org.
- Ubuntu, from cloud-images.ubuntu.com.
- The Cloudflare program from github.com, or the Tailscale program from pkgs.tailscale.com, the first time you choose that kind of public link.

## What your servers connect to

A server has web access only if you turn it on. Ubuntu and the apps in it then make connections of their own, for example to download updates. Docker, Podman and Kubernetes come from Ubuntu's and k3s's websites, and app images come from places such as Docker Hub. Their makers decide what those programs send. We don't control it.

## When you put an app online

Nothing is public until you press Go live. Visitors' traffic then passes through the company you chose, which can read it and sees visitors' internet addresses. That company's own privacy policy applies, and its program may send it technical information.

- Temporary link: Cloudflare carries the traffic. If you invite people by email address, those addresses go to Cloudflare, which sends them a code.
- Free permanent address: Tailscale carries the traffic. You sign in on Tailscale's website, and the server becomes a device in your account, under a name that starts with green-. The certificate for your address comes from Let's Encrypt. Certificates are listed publicly, so other people can find the address.
- Your own domain: Cloudflare carries the traffic. You sign in on Cloudflare's website, and Green Server creates a tunnel and a DNS record for the address you type.

For the two Cloudflare choices, the app also asks Cloudflare's public DNS service whether the new address works yet.

Cloudflare's privacy policy: https://www.cloudflare.com/privacypolicy/

Tailscale's privacy policy: https://tailscale.com/privacy-policy

If visitors give your app personal details, you are responsible for how you handle them.

## Keys and sign-ins

Green Server never sees the passwords you type on Cloudflare's or Tailscale's websites.

- The key for your own domain is encrypted for your Windows user and stays on this computer until you press Disconnect. It is used only to talk to Cloudflare. A server gets only the key of its own tunnel.
- The Tailscale sign-in is kept inside the server that uses it, until you press Sign out. A backup of that server can contain it, so keep such backups private.

## Windows and other websites

The app's window uses Microsoft's WebView2, a part of Windows. Microsoft decides what WebView2 itself sends, and your Windows privacy settings apply. We have not examined that part.

If you open the GitHub page or the donation page, your browser opens that website and its own privacy policy applies. Payments are handled there. The app never sees them.

## Removing your data

Deleting a server in the app erases its disk. Backups stay until you delete them. Uninstalling Green Server leaves the folder LocalServer in place, so that you don't lose servers by accident. To remove everything, delete that folder, the folders called app.localserver.desktop and your backups. To clean up your online accounts too, press Sign out or Disconnect in the app before you uninstall it.

## Changes and questions

If this text changes, the new version comes with a new version of the app, and older versions stay visible on GitHub.

Contact: https://github.com/priyaranjan21

Messages on GitHub can be public, so leave out anything private.

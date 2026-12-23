@@ servers | Guides | Servers: start, stop, sizes
You can have several servers. Each has its own Linux, memory, disk and apps, and they can’t reach each other.

## States

| You see | Meaning |
|---|---|
| Being created | Its disk is being prepared |
| Waking up | Linux is starting |
| Running | Ready to use |
| Shutting down | Apps are closing and files are being saved |
| Asleep | Off. It uses no memory or processor. Its files are kept. |
| Backing up | Off, while a copy is made |
| Failed | It couldn’t be made. The reason is on its page. |

@fig overview-asleep | A server that is asleep.

## Start and stop

- Press **Start server** at the top or on **Overview**.
- Press **Stop** to shut down safely, as with a power button. It can take up to two minutes. Public links close.
- Press **Force off**, then **Cut the power now**, only when Stop doesn’t work. Unsaved data in the server is lost. If the server hangs, this can take 15 seconds or more.

Apps with **Start again after a crash or a restart** ticked come back with the server. In our tests Docker was ready about 30 seconds after a start, and Kubernetes after about 43.

## Add another server

Press **Add a server** on the left. The downloads are already there, so you only choose a name and a size.

A server starts only if enough memory stays free for Windows: 1 GB for a single server, or 2 GB when another one is on.

## Change the size

1. Stop the server and open **Settings**.
2. Move the sliders, or press one of the two quick sizes.
3. Press **Save size**, then start the server.

@fig settings | Size and web access can be changed while the server is asleep.

The disk can grow but never shrink.

@@ overview-details | Guides | The Overview page
The first tab shows how a server is doing, and holds the buttons you need most.

@fig overview-full | The whole Overview page of a running server.

| Part | What it tells you |
|---|---|
| **The house** | A lit window is a running app, with its name. An app that stopped is dark. When the server sleeps, the whole house is dark. |
| **Processor and Memory** | What the server uses now, and the last minutes as a line. It’s measured while the window is open. |
| **What would you like to do?** | Shortcuts to run an app, copy a project in, or open a terminal |
| **Who gets this computer?** | [Hosting, Balanced and Personal](#sharing-pc) |
| **Tools in this server** | Install [Docker, Podman](#docker) or [Kubernetes](#kubernetes) |
| **Details** | System, size, last start, disk use, data received and sent, and the [SSH](#ssh) command |

@@ sharing-pc | Guides | Hosting, Balanced and Personal
Three buttons on **Overview** decide who gets your computer’s power right now.

@fig modes | Green Server asks before it restarts anything.

| Button | What happens |
|---|---|
| **Hosting** | The server gets up to half of your processor and memory. |
| **Balanced** | The server gets up to a quarter. Good for every day. |
| **Personal** | All servers stop. Your PC is all yours. |

Sizes depend on the memory that is free at that moment, and always leave 2 GB for Windows. If a button says **Needs more free memory**, close some programs.

Changing between Hosting and Balanced restarts the server. In our tests that took 15 to 85 seconds. Apps are away meanwhile, and public links close.

A size that is too large is refused, and the server stays on. If the server can’t start with its new size, it’s meant to go back to the old one. We haven’t tested that last part.

!!! note "Using an older version?"
    Versions from before December 23, 2026 can offer too little memory here. Update, or change the size in **Settings**.

@@ web-access | Guides | Web access
A server starts closed. Web access lets it reach public websites, to download software and call web services.

## Turn it on or off

- For a new server, tick **Give the server web access**.
- Later, stop the server, open **Settings** and press **Turn web access on**. Then start it again.

## What it allows

| Allowed | Blocked |
|---|---|
| Public websites on ports 80 and 443 | Your PC and its files |
| `apt`, `pip`, `npm`, `docker pull` | Your router, printer and other home devices |
| Programs in containers | Everything else: ping, mail, custom ports, IPv6 |

Web access works while Green Server is open. Closing the window with [**Keep hosting in the background**](#background) keeps it working.

## If a program can’t connect

The server reaches the web through a filter, set with the usual `HTTP_PROXY` and `HTTPS_PROXY` variables. Most tools follow them by themselves. A program that ignores them can’t get out, so look for a “proxy” setting in its instructions.

Node.js needs `NODE_USE_ENV_PROXY=1` for its built-in `fetch`. **Run this Node.js app** sets it for you.

@@ docker | Guides | Docker and Podman
Both run apps in containers. Choose Docker if you’re not sure.

| Tool | Choose it when |
|---|---|
| **Docker** | You want the usual choice, which most guides assume |
| **Podman** | You want containers without a background service |

## Install

1. Make sure [web access](#web-access) is on and the server is running.
2. On **Overview**, press **Install** under the tool. One is installed at a time.

@fig tool-installing | Docker is being installed.

With both installed, buttons in the **Apps** tab switch between them. Each has its own containers and images.

## Use them in the terminal

```bash
docker ps
docker compose version
```

Docker works without `sudo`, and Docker Compose is included.

!!! note "Using Podman"
    If Podman can’t find an image, write its full name, such as `docker.io/library/nginx:alpine`. For apps that must come back by themselves after a restart, use Docker. We haven’t tested that with Podman.

@@ apps | Guides | Apps
The **Apps** tab shows every container in your server and lets you run new ones.

@fig apps | Four running apps and one that has stopped.

## Run an app

Press **Run an app**, choose an example or fill in the form, and press **Run**.

@fig apps-run | The form, filled in by the Website example.

1. **Examples.** Each one fills in the form. Nothing starts until you press Run.
2. **Image.** The packaged app to download. Thousands are listed on [Docker Hub](https://hub.docker.com).
3. **Name.** What you want to call it. Each name can be used once.
4. **Ports.** The server’s port, then the app’s own port. `8080:80` means “port 80 in the app answers on 8080”. Separate several with a space, and add `/udp` for games that need it.
5. **Start again after a crash or a restart.** Keep this ticked for anything that should stay up.
6. **Let this computer open its ports.** Makes the app answer on `127.0.0.1`.

## The examples

| Example | Image | Port |
|---|---|---|
| Empty website | `nginx:alpine` | 8080 |
| Database | `postgres:17-alpine` | 5432 |
| Fast storage | `redis:7-alpine` | 6379 |
| Uptime monitor | `louislam/uptime-kuma:1` | 3001 |
| Block game | `ubuntu:24.04` | 30000, UDP |

## More choices

- **Variables** are settings for the app, one per line, as `NAME=value`.
- **Kept folders** are volumes, one per line, as `name:/path`. Data there survives when you remove the app. Without one, removing the app deletes its data.
- **Command** replaces what the image normally runs.

## Manage an app

| Button | What it does |
|---|---|
| **Open** | Opens the app in your browser |
| **Copy** | Copies the address, for apps that aren’t websites |
| **Go live** | Gives it a [public link](#go-live) |
| **Stop**, **Start**, **Restart** | Controls the container |
| **Logs** | Shows the last 500 lines the app wrote |
| **Remove** | Deletes the container after a second press. Kept folders stay. |

@fig apps-logs | An app’s logs. Press Refresh for newer lines.

**Downloaded images** at the bottom lists what takes up space. Press **Remove** to delete one that no app uses.

@@ kubernetes | Guides | Kubernetes
Kubernetes keeps a chosen number of copies of an app running, and replaces the ones that fail. Green Server uses k3s, a small and complete version. It’s easiest once you know [containers](#apps).

## Install

1. Give the server at least 2 GB of memory, and turn [web access](#web-access) on.
2. On **Overview**, press **Install** under **Kubernetes (k3s)**.
3. Open the **Kubernetes** tab.

The very first start downloads its parts and can take several minutes. Keep Green Server open until it’s done.

## Describe what you want

Press **Apply YAML**. The box starts with a working example. Edit it and press **Apply**.

@fig kubernetes-yaml | The example runs two copies of nginx.

## The lists

| List | Shows | Buttons |
|---|---|---|
| **Workloads** | Your apps, and how many copies are ready | Fewer, More, Restart, Delete |
| **Pods** | The running copies | Logs, Delete |
| **Services** | Fixed addresses that lead to pods | Delete |

Tick **Show Kubernetes’ own parts** to see the pods that run the cluster itself.

## Open an app in your browser

Add a Service of type `NodePort` with a port from 30000 to 32767, then open that port in the **Ports** tab. [This tutorial](#host-kubernetes) shows it step by step.

## Use kubectl

`kubectl` works in the terminal without `sudo`:

```bash
kubectl get pods --all-namespaces
kubectl describe deployment web
```

@@ terminal | Guides | Terminal
A real Linux shell in your server.

@fig terminal | A shell with a few commands typed in.

- Type a command and press Enter.
- **New tab** opens another shell. Use one to watch logs while you work in the other.
- **Close tab** ends the shell and what runs in it.

You are the user `ubuntu`. Put `sudo` in front of a command that needs administrator rights. It doesn’t ask for a password.

## Useful commands

| Command | What it does |
|---|---|
| `ls -la` | Lists the files here |
| `cd my-shop` | Goes into a folder |
| `free -h` | Shows memory |
| `df -h /` | Shows disk space |
| `sudo apt update && sudo apt install -y htop` | Installs a program (needs web access) |
| `docker logs -f website` | Follows an app’s logs. Press Ctrl+C to stop. |
| `sudo poweroff` | Shuts the server down |

To connect with another program, see [SSH](#ssh).

@@ ssh | Guides | SSH and SFTP
Other programs on your PC can log in to the server too, such as Windows Terminal, VS Code or WinSCP.

@fig details | The SSH command is under Details on Overview. The Ports tab shows it as well.

1. Start the server and copy the command from **Overview** or **Ports**.
2. Paste it into Windows Terminal and press Enter.
3. The first time, type `yes` to trust the server.

```powershell
ssh -i "C:\Users\you\AppData\Local\LocalServer\servers\3f9a1c20\login" -p 52144 ubuntu@127.0.0.1
```

There is no password. The `login` file is the key. Don’t share it.

!!! note "The port can change"
    If another program has taken the port, the server gets a new one when it starts. Copy the command again if it stops working.

## Copy files with scp

It takes the same key and port, with a capital `-P`:

```powershell
scp -i "C:\Users\you\AppData\Local\LocalServer\servers\3f9a1c20\login" -P 52144 photo.jpg ubuntu@127.0.0.1:/home/ubuntu/
```

## Work in VS Code

Install the **Remote - SSH** extension, choose **Add New SSH Host** and paste the whole command.

@@ files | Guides | Files
Browse, edit and create files in the server. They are separate from your Windows files. The server can’t open your folders, and only gets the copies you send.

@fig files | Your home folder in the server.

- Press a folder to open it. The path at the top leads back.
- Press a file to edit it.
- Type a name at the bottom, then press **Create file** or **Create folder**.
- Press **Delete**, then **Really delete**, to remove something. There is no recycle bin.

## Edit a file

@fig files-edit | The built-in editor.

Press **Save** when you’re done. If something else changed the file meanwhile, Green Server refuses to overwrite it. Close the file and open it again.

The editor opens text files up to 1 MB. Use the terminal for larger ones.

## Copy a project in

1. Go to the folder that should hold the copy.
2. Press **Copy a project in** and choose a folder on your PC.
3. Check what will be copied, and what is left out.
4. Choose a name and press **Copy**.

@fig files-copy | You see every file before anything is copied.

One copy can hold up to 1,000 files and 100 MB. The new folder’s name must not exist yet.

### What is never copied

| Left out | Examples |
|---|---|
| Passwords and keys | `.env`, `*.pem`, `*.key`, `id_rsa`, `credentials`, `secrets` |
| Hidden files | `.git`, `.vscode` |
| Folders that can be rebuilt | `node_modules`, `dist`, `build`, `target`, `venv`, `vendor` |
| Links | Shortcuts to other places on the disk |
| Names with spaces or symbols | `my photo.jpg`, `résumé.pdf` |

If your app needs settings from `.env`, type them under **Variables** when you run it.

@@ ports | Guides | Ports
A port is a numbered door. Open one, and an app in the server answers on your PC.

@fig ports | Four open ports and the SSH command.

1. Type the port that the app uses in the server, such as 8080.
2. Leave **Port on this computer** empty for the same number, or type another one.
3. Choose **TCP** for most apps, or **UDP** for some games.
4. Press **Open port**, then **Open**.

Apps you start with **Let this computer open its ports** ticked do this for you.

## Good to know

- Only this computer can use the address `127.0.0.1`. Your home network and the internet can’t.
- Open ports are remembered and come back after a restart.
- UDP ports answer only while Green Server is open.
- **Another program already uses this port** means the number is taken on your PC. Type a different one under **Port on this computer**.

@@ go-live | Guides | Public links (Go live)
**Go live** gives one app an address that people outside your home can open. You don’t change your router, and your home address stays hidden from visitors.

| Kind of link | Address | Account | State |
|---|---|---|---|
| **Temporary link** | New each time | None | {ok} |
| **Free permanent address** | Always the same | Tailscale | {ok} |
| **My own domain** | You choose it | Cloudflare, and a domain | {ok} |

!!! danger "Before you share"
    - If someone breaks into your app, everything in that server is at risk. Use a separate server for public apps, and keep nothing private in it.
    - The company that carries the link can read what passes through it.
    - Anyone with an open link can use the app, unless the app asks for a password.

## Temporary link

1. Press **Go live** next to an app in **Apps** or **Ports**.
2. Choose **Temporary link**.
3. Choose who may open it:
    - **Only people I invite.** Type their emails. They get a code by email and need no account. Write `*@example.com` for everyone at a company or school. You can invite up to 100 addresses.
    - **Anyone with the link.**
4. Read the terms and the privacy policy. Tick the box if you accept them.
5. Press **Go live**.

@fig live-form | The form for a temporary link.

Making the link can take a few minutes. Then a green bar shows the address on every tab, so you never forget that something is public.

@fig live-on | Copy the link, open it, or stop sharing.

## Free permanent address

This uses Tailscale Funnel. The address stays the same, and each server can share one app this way.

@fig live-tailscale | The form for a permanent address.

1. Choose **Free permanent address**, read the terms and press **Go live**.
2. When the bar shows **Open this page to continue**, press it. You can also press **Copy its address** and paste that into your browser. Sign in or make an account, and approve the server.
3. The button may come back once more, to allow public access. Tailscale calls this Funnel.
4. The bar shows the address when it’s ready. In our test that took about 40 seconds.

@fig live-visit | Green Server waits here while you sign in.

Use **the same account on every page**. Signing in with two different accounts makes it fail.

The server becomes a device in your Tailscale network. If someone breaks into it, they may be able to reach your other Tailscale devices.

### Sign out

Open **Settings**, find **Connected accounts** and press **Sign out** while the server is running. You have to do this before you can delete the server.

@fig accounts | A server that is signed in to Tailscale.

## My own domain

For a domain you already own and use with Cloudflare.

@fig live-domain | The form, once Cloudflare is connected.

1. Choose **My own domain**, read the terms and press **Connect Cloudflare**.
2. In your browser, sign in, choose your domain and allow access.
3. Back in Green Server, type an address such as `shop.example.com`. Press **Go live**. In our test the page opened in under a minute.

Green Server creates the address and never replaces one that’s already in use, so your existing website stays as it is. It keeps a key for that one domain, encrypted on your PC, until you press **Disconnect**.

Visitors who type `http://` are sent to the secure `https://` address.

### Remove an address

After **Stop sharing**, the address stays in your Cloudflare account, ready for next time. Until then, visitors see an error page from Cloudflare. To remove it for good:

1. Press **Stop sharing** in the bar.
2. Press **Go live** next to an app and choose **My own domain**.
3. Under **Addresses Green Server made**, press **Remove**, then **Remove for good**.

@fig addresses | Each address that Green Server made has its own Remove button.

!!! warning "Remove first, disconnect later"
    After **Disconnect**, Green Server can’t remove addresses any more. You would have to delete the DNS records in Cloudflare yourself.

## Stop sharing

Press **Stop sharing** in the bar. Links also close when the server stops or Green Server closes. They never come back by themselves, not even with a schedule.

@@ backups | Guides | Backups
A backup is a full copy of a server: its apps, databases and files. Make one before a big change.

@fig backups | Backups of this server, and of your others.

## Make a backup

1. Open **Backups**.
2. Press **Choose a folder** and pick one on an external drive. Otherwise, backups go to the same drive as your servers, and you lose both if it breaks.
3. Press **Back up now**.

A running server stops while it is copied, then starts again. The copy is compared with the original before it counts as finished.

@fig backup-copying | You can cancel. The unfinished copy is removed.

In our test, a 971 MB backup took 36 seconds. The drive needs room for the copy plus 5 GB.

!!! warning "Backups are not encrypted"
    Anyone who can open the folder can read what is in the server.

## Restore

1. Press **Restore as new**, type a name and press **Restore**.
2. Start the new server when it’s ready.

@fig backup-restore | Restoring always makes a new server.

Your old server isn’t touched. The new one differs in a few ways:

- Its ports on your PC have new numbers. Look in **Ports**.
- It has no public links and is signed out of every account.
- It has no schedule.
- Its terminal still shows the old name.

If a backup was changed or damaged, Green Server says so and doesn’t restore it.

## Delete a backup

Press **Delete**, then **Delete for good**. Backups on a drive that isn’t connected are not in the list.

@@ schedule | Guides | Schedule
Let a server start and stop by itself, for example only during working hours.

@fig schedule | On from 8:00 to 17:00, Monday to Friday.

1. Open **Settings** and find **Schedule**.
2. Tick the days. Set **Start at** and **Stop at**.
3. Press **Add**. You can add more times for the same server.

If the stop time is earlier than the start time, it means the next day.

## Good to know

- Schedules work while Green Server is open, also in the background. Tick **Open Green Server in the background when I sign in to Windows** so that you don’t have to think about it.
- Adding a schedule changes nothing right away. It acts at the next start or stop time.
- You can still start and stop the server yourself.
- Public links stay off until you turn them on.

@@ power | Guides | Power and battery
These choices are in **Settings** and count for all your servers.

@fig power | Keeping the PC awake, and the battery level.

## Keep this computer awake

Tick **Keep this computer awake while a server is on**. It works only while your PC is plugged in. Closing the lid or choosing Sleep still puts it to sleep. It’s off at first.

## When the battery is low

Choose a level from 5% to 50%, or **Do nothing**. At that level, public links close and all servers shut down safely. It’s set to 10% at first. A warning appears earlier on every tab.

@fig battery | The warning on a laptop that isn’t plugged in.

!!! note "Not confirmed yet"
    These features haven’t been tried with a real battery or a sleeping laptop. Save your work, and don’t rely on them for important data.

When you shut Windows down, Green Server asks your servers to stop first. Windows may say that it is waiting for Green Server. Let it finish.

@@ background | Guides | Closing and the background
When you close the window while a server is on, Green Server asks what to do.

@fig close | Three ways to close.

| Choice | Servers | Web access, games, public links |
|---|---|---|
| **Keep hosting in the background** | Stay on | Keep working |
| **Stop the servers, then close** | Shut down safely | End |
| **Close, and leave the servers on** | Stay on | End until you open it again |

In the background, Green Server sits next to the clock. Press its icon to open the window. Right-click it for **Open Green Server** and **Close Green Server**.

@@ logs | Guides | Logs
Look here first when something goes wrong.

- **Server screen** shows what Linux printed while it started, like a monitor plugged into the server.
- **Engine** shows what Green Server did: starts, stops, installs, ports, links and errors. The last 1,000 lines are kept, also after you close the app.

@fig logs | The Server screen, with the messages of a normal start.

@fig logs-engine | The Engine log, with the time of each step.

For one app’s messages, press **Logs** next to it in [Apps](#apps). For a pod, use the [Kubernetes](#kubernetes) tab.

@@ about-app | Guides | About, support and privacy
Press the **i** icon beside the name Green Server. It’s there on every page.

@fig about | The About panel.

| Button | What it opens |
|---|---|
| **Support this project** | The [payment page](https://priyaranjan21.github.io/green-server/donate/), where you can give something towards the work |
| **Read the guide** | This documentation |
| **See the code on GitHub** | The source code of Green Server |
| **Privacy policy** | What stays on your PC, what is downloaded, and what passes through Cloudflare or Tailscale |

The first three open in your browser. The privacy policy opens inside the app, so you can read it without internet. All four are also at the bottom of **Settings**.

The panel shows the version number too. Please mention it when you report a problem.

## Licence

Green Server is free software under the GNU General Public License, version 3. You may use, change and share it. If you pass on a changed version, you have to share its code under the same licence. It comes without a warranty.

@@ delete-server | Guides | Delete a server
Deleting erases the server’s disk with all its apps, databases and files. It can’t be undone, so [make a backup](#backups) first if you may need it.

1. If **Settings** shows connected accounts, sign out of them first.
2. Stop the server.
3. Open **Settings** and scroll to **Delete this server**.
4. Type its name and press **Delete server**.

@fig delete | You type the name, so it can’t happen by accident.

Backups are kept. Your other servers and the downloaded Ubuntu are not affected.

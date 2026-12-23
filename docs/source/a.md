@@ home | Start here | About Green Server
Green Server turns a Windows computer into a real server. It creates Ubuntu Linux servers inside your PC, each with its own memory and disk, and gives you one window to run websites, apps, databases, games, Docker and Kubernetes in them. Windows keeps working as usual.

## Where to begin

- New here? Follow [Install Green Server](#install), then [Create your first server](#first-server).
- Have a project ready? Go to [Host a Node.js app](#host-node), [Host a Python app](#host-python) or [Host a website](#host-website).
- Looking for one feature? Open [All features, A to Z](#a-to-z).
- Something went wrong? See [Troubleshooting](#troubleshooting).

## The window at a glance

@fig overview | The Overview page of a running server. The numbers are explained below the picture.

1. **Your servers.** Pick one, or add another.
2. **State.** Running, Asleep, Waking up and so on.
3. **Power.** Stop, or force off.
4. **Tabs.** One for each part of the server.
5. **Live use** of processor and memory.
6. **Your apps.** Each lit window in the house is one running app.
7. **This computer.** What your PC has in total.

The **i** icon beside the name Green Server opens [About](#about-app), on every page.

## Words used in these pages

| Word | Meaning |
|---|---|
| Server | A computer that answers others. Here it is a virtual one that lives inside your PC. |
| Virtual machine | The technique behind it: a complete computer made by software, separate from Windows. |
| Container | A sealed box inside the server that holds one app and everything it needs. |
| Image | The packaged app that a container is made from, such as `nginx:alpine`. |
| Port | A numbered door. An app listens on one, and you open it to reach the app. |
| Volume | A folder that is kept when its container is removed. |
| Thread | A share of your processor. A 12-thread PC can give 4 to a server. |

!!! note "About the pictures"
    The pictures show the app’s own screens filled with sample data. Your names, sizes and times will differ. Select a picture to enlarge it.

@@ install | Start here | Install Green Server
The installer is small and needs no administrator rights. The big downloads, QEMU and Ubuntu, come later in the app.

## What your computer needs

| Part | Needed |
|---|---|
| System | 64-bit Windows 11. Home edition is enough. |
| Processor | Intel or AMD, with virtualization turned on |
| Memory | 4 GB at the very least. 8 GB or more is comfortable, because Windows needs its share. |
| Free disk space | 15 GB or more, plus room for your apps |
| Internet | About 1.1 GB of downloads the first time |

You don’t need administrator rights to run Green Server. You may need them once, to turn on a Windows feature.

## Download and install it

1. Open the [Releases page](https://github.com/priyaranjan21/green-server/releases) of Green Server on GitHub.
2. Under the newest version, download the file that ends in `x64-setup.exe`. For version 0.3.0 it’s `Green-Server_0.3.0_x64-setup.exe`.
3. [Check the file](#check-your-download), then open it. If Windows warns you, see [“Windows protected your PC”](#windows-protected-your-pc).
4. On **Welcome to Green Server Setup**, press **Next**.
5. **Choose Install Location** proposes a folder of your own user. You can leave it. When you press **Next**, the installation starts right away. It needs about 15 MB.
6. On **Installation Complete**, press **Next**.
7. On the last page, leave **Run Green Server** ticked and press **Finish**. Untick **Create desktop shortcut** if you don’t want one.

The Green Server window opens. Now [create your first server](#first-server).

## Check your download

Download Green Server only from its Releases page. This check shows that your file is the one we published there:

1. On the Releases page, open `SHA256SUMS.txt`.
2. Open PowerShell in your Downloads folder and run this command.
3. Compare the long number with the one in the text file. Capital and small letters don’t matter.

```powershell
Get-FileHash .\Green-Server*.exe
```

!!! danger "If the numbers differ, don’t open the file"
    Delete it and download it again, only from the Releases page.

## “Windows protected your PC”

Windows shows this window because the installer isn’t signed yet:

> **Windows protected your PC**
>
> Microsoft Defender SmartScreen prevented an unrecognized app from starting. Running this app might put your PC at risk.

The warning means that Windows doesn’t know the publisher. It doesn’t tell you whether the file is good, so [check your download](#check-your-download) first. If you haven’t done that yet, press **Don’t run**.

If the numbers match:

1. Open the installer again and press **More info**.
2. Windows shows the app as `Green-Server_0.3.0_x64-setup.exe` and the publisher as **Unknown publisher**. Check that the name is the same as your file.
3. Press **Run anyway**.

## Update

Green Server doesn’t update itself. Close it, then download the newer installer and run it over the old version. Your servers are kept in a different folder.

!!! note "Back up first"
    Installing the same version again left servers untouched in our test. Going from one version to a newer one hasn’t been tried yet, so make a [backup](#backups) of anything important.

## Uninstall

1. Close Green Server, also in the [background](#background).
2. Open Windows **Settings**, then **Apps**, then **Installed apps**.
3. Find Green Server and choose **Uninstall**.
4. Leave **Delete the application data** unticked. We haven’t tested what it removes.

Your servers and downloads stay on your PC. To remove them too, see [Remove Green Server completely](#remove-green-server-completely).

## Turn on virtualization

Green Server checks this for you on its first page. If something is missing, it says so in red.

@fig setup-problem | A missing Windows feature, and how to fix it.

**“Windows does not let programs use its hypervisor”**

1. Press the Windows key, type *Turn Windows features on or off* and open it.
2. Tick **Windows Hypervisor Platform** and press **OK**.
3. Restart your computer.
4. Open Green Server and press **Check again**.

**“Hardware virtualization is turned off”**

1. Restart your computer and open its firmware settings (UEFI or BIOS). The key is often F2, F10 or Delete.
2. Turn on **Intel VT-x**, or **AMD-V** (also called SVM).
3. Save, restart and press **Check again**.

@@ first-server | Start here | Create your first server
Most of the time goes into downloading about 1.1 GB. At the end you have a running Ubuntu server with a website on it.

## 1. Check your computer

Open Green Server. The first step checks your PC by itself. Continue when it shows a green tick.

@fig setup-check | The first page. Step 1 is already done here.

## 2. Get the two parts

Press **Download** next to each one. Both are free, and you download them once.

- **QEMU**, about 329 MB, is the program that runs virtual machines. It stays in Green Server’s own folder. Nothing is installed in Windows.
- **Ubuntu Server** is the Linux system inside your server. Version 26.04 LTS is about 807 MB, and 24.04 LTS about 580 MB.

@fig setup-get | Both downloads show their progress. You can cancel at any time.

Every download is checked against a known fingerprint, so a damaged file is never used.

## 3. Choose the size and create it

@fig setup-create | The form for a new server.

1. **Name.** Small letters, numbers and dashes, up to 40.
2. **System.** Ubuntu 26.04 LTS is a good choice.
3. **Quick sizes.** *Keep my computer fast* gives the server about 30% of your PC. *Give the server more* gives about 60%.
4. **Sliders** for exact values. The disk is a maximum. The file grows only as the server fills it.
5. **Web access.** Tick this. Docker, Podman and Kubernetes can’t be installed without it.
6. **Create server.** It is made and started for you.

@fig overview-waking | The house stays dark while Linux starts.

In our tests, a new server was ready 53 seconds after pressing the button. Later starts took about 25 seconds.

## 4. Install Docker

On **Overview**, find **Tools in this server** and press **Install** under **Docker**. It takes a few minutes.

@fig tools | The three tools you can install.

## 5. Run a website

1. Open the **Apps** tab and press **Run an app**.
2. Press the **Website** example. It fills in the form.
3. Press **Run**.
4. When the website appears in the list, press **Open**.

Your browser shows the nginx welcome page from your own server. Next, [host your own website](#host-website).

!!! note "Already have a website on another server?"
    Two servers can’t use the same port on your PC, so the app says that 8080 is taken. Open the [Ports](#ports) tab and open port 8080 of this server under another number, such as 8081.

@@ features-status | Start here | What works today
Green Server is young. This page says plainly what has been tried on real servers, so you know what to rely on. The tests ran on one Windows 11 Home laptop with 16 GB of memory in December 2026.

| Feature | State |
|---|---|
| Installing, installing again and uninstalling | {ok} |
| Updating to a newer version | {no} |
| Create, start, stop, force off and delete a server | {ok} |
| Docker, Podman and Kubernetes (k3s) | {ok} |
| Node.js, Python, website, database and block game apps | {ok} |
| Terminal, files, ports and logs | {ok} |
| Backup, cancel a backup, restore as a new server | {ok} |
| Two servers at once, separate from each other | {ok} |
| Schedules, and running in the background | {ok} |
| Temporary public link (Cloudflare) | {ok} |
| Hosting and Balanced sizes | {ok} |
| Going back to the old size when a new one fails to start | {no} |
| Free permanent address (Tailscale) | {ok} |
| Inviting people to a temporary link | {part} Strangers are asked to sign in. Opening the link with an emailed code hasn’t been tried |
| My own domain (Cloudflare), with https and removing an address | {ok} |
| Disconnecting a Cloudflare account | {no} |
| Opening by itself when you sign in to Windows | {no} |
| Keep awake, laptop sleep, low battery shutdown | {no} |

## Not available

- Reaching an app from other devices on your home network. Ports open on your own computer only. A [public link](#go-live) is the way to share an app.
- Public links for games. The app lists this as coming later.
- Joining several computers into one group.

@@ host-website | Tutorials | Host a website
Put a folder of HTML, CSS and images on your server and open it in your browser.

**Before you start:** a running server with [Docker installed](#docker).

1. On your PC, make sure the folder has an `index.html` at its top level.
2. Open the **Files** tab and press **Copy a project in**. Choose the folder.
3. Check the list of files and press **Copy**.
4. You are now inside the copied folder. Press **Run this website**.
5. The form is filled in for you. Press **Run**.
6. Press **Open** next to your website.

!!! warning "Built with React, Vue or Vite?"
    Green Server never copies folders named `dist` or `build` from inside a project. Build your site, then choose the `dist` or `build` folder itself in step 2.

## What was filled in

| Field | Value | Meaning |
|---|---|---|
| Image | `nginx:alpine` | A small web server |
| Ports | `8080:80` | nginx listens on 80, and you reach it on 8080 |
| Kept folders | `/home/ubuntu/portfolio:/usr/share/nginx/html:ro` | nginx reads your folder and can’t change it |

## Change the site

Open the file in **Files**, edit it and press **Save**. Reload the browser. The website reads the folder directly, so there is nothing to restart.

## Share it

Press **Go live** next to the website. See [Public links](#go-live).

@@ host-node | Tutorials | Host a Node.js app
Run your own Node.js project in a container that has Node.js 22 ready.

**Before you start:** a running server with [Docker installed](#docker) and [web access](#web-access) on.

## A project to try

Make a folder called `my-shop` on your PC with these two files.

`package.json`

```json
{
  "name": "my-shop",
  "scripts": { "start": "node server.js" }
}
```

`server.js`

```js
const http = require("node:http");

const port = process.env.PORT || 3000;
const host = process.env.HOST || "0.0.0.0";

http.createServer((request, response) => {
  response.setHeader("Content-Type", "text/html");
  response.end("<h1>Hello from my own server</h1>");
}).listen(port, host, () => {
  console.log(`Listening on ${host}:${port}`);
});
```

!!! warning "Listen on 0.0.0.0, not localhost"
    An app that listens on `localhost` can only be reached from inside its own box. Use the `PORT` and `HOST` variables as above.

## Copy it in and run it

1. Open **Files** and press **Copy a project in**. Choose `my-shop` and press **Copy**.
2. Press **Run this Node.js app**.

@fig files-project | Green Server recognises the project and offers to run it.

3. Check the form and press **Run**.
4. Press **Open** next to `my-shop`. Your browser shows the page at `http://127.0.0.1:3000`.

@fig project-run | The form, filled in from your project.

## How Green Server decides what to run

- It sees a Node.js project when the folder has a `package.json`. A `server.js`, `index.js`, `app.js` or `main.js` also counts if there is no `index.html`.
- With a `start` script, it runs `npm start`. Otherwise it runs the main file.
- If the project has dependencies, it runs `npm install` first. The first start then takes longer.

`node_modules` is never copied from your PC. Packages are installed fresh in the server, in a volume of their own.

## Change the code

Edit the file in **Files**, press **Save**, then press **Restart** next to the app. If it doesn’t start, press **Logs**.

@@ host-python | Tutorials | Host a Python app
Run a Python project in a container with Python 3.13.

**Before you start:** a running server with [Docker installed](#docker) and [web access](#web-access) on.

## A project to try

Make a folder called `my-api` with one file, `main.py`.

```python
import os
from http.server import BaseHTTPRequestHandler, HTTPServer


class Hello(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.end_headers()
        self.wfile.write(b"Hello from Python on my own server\n")


address = (os.environ.get("HOST", "0.0.0.0"), int(os.environ.get("PORT", "8000")))
print("Listening on", address)
HTTPServer(address, Hello).serve_forever()
```

## Run it

1. Open **Files**, press **Copy a project in**, choose `my-api` and press **Copy**.
2. Press **Run this Python app**, then **Run**.
3. Press **Open**. The page is at `http://127.0.0.1:8000`.

## How Green Server decides what to run

- It looks for `manage.py`, `main.py`, `app.py`, `server.py` or `bot.py`.
- A `requirements.txt` is installed first with `pip`.
- With a `manage.py`, it starts Django’s development server on port 8000. That is fine for learning, not for a busy public site.

**FastAPI or Flask?** Start the server from `main.py` itself. For FastAPI, add `fastapi` and `uvicorn` to `requirements.txt` and end the file with this:

```python
if __name__ == "__main__":
    import uvicorn
    uvicorn.run(app, host="0.0.0.0", port=8000)
```

@@ host-database | Tutorials | Run a database
Run PostgreSQL and connect to it from your PC or from another app.

1. Open **Apps**, press **Run an app**, then **Database**.
2. Open **More choices**. Copy the value of `POSTGRES_PASSWORD` and keep it somewhere safe. It is random and new each time.
3. Press **Run**.

@fig apps-more | The database example, with its password and its kept folder.

## Connect from your PC

Use any PostgreSQL program, such as DBeaver or pgAdmin.

| Setting | Value |
|---|---|
| Host | `127.0.0.1` |
| Port | `5432` |
| User and database | `postgres` |
| Password | The value you copied |

If PostgreSQL already runs on your PC, port 5432 is taken. Then use `5433:5432` under **Ports** and connect to port 5433.

## Connect from another app in the same server

Inside a container, `127.0.0.1` means the container itself. Use the address of Docker’s own network, normally `172.17.0.1`, with port 5432.

## Try it in the terminal

```bash
docker exec -it database psql -U postgres -c "select version();"
```

## Where the data is

The data is in a volume called `database`. It stays when you stop, restart or remove the app. It goes when you delete the server, so [make backups](#backups).

Databases never get a **Go live** button. They don’t belong on the public internet.

@@ host-game | Tutorials | Run a game server
The **Block game** example runs Luanti, a free block-building game, as a server on your PC.

**Before you start:** a running server with [Docker installed](#docker) and [web access](#web-access) on.

1. Open **Apps**, press **Run an app**, then **Block game**.
2. Press **Run**. The first start installs the game, which can take a few minutes. Press **Logs** to follow it.
3. Install the free [Luanti](https://www.luanti.org) client on your PC.
4. In Luanti, open **Join Game**. Type address `127.0.0.1` and port `30000`, then a player name and a password.

The world is kept in a volume called `block-game`, so it survives a restart.

!!! note "Only your own computer can join for now"
    Ports open on your PC alone. Public links for games are listed in the app as coming later.

## Other games

Many games offer a Docker image. Fill in its name, and add `/udp` to the port when the game’s instructions say UDP, such as `30000:30000/udp`. UDP games answer only while Green Server is open.

@@ host-kubernetes | Tutorials | Run an app on Kubernetes
Run two copies of a website and let Kubernetes keep them going.

**Before you start:** a running server with [Kubernetes installed](#kubernetes).

1. Open the **Kubernetes** tab and press **Apply YAML**.
2. Replace the text with this, then press **Apply**.

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: web
spec:
  replicas: 2
  selector:
    matchLabels: { app: web }
  template:
    metadata:
      labels: { app: web }
    spec:
      containers:
        - name: web
          image: nginx:alpine
          ports:
            - containerPort: 80
---
apiVersion: v1
kind: Service
metadata:
  name: web
spec:
  type: NodePort
  selector: { app: web }
  ports:
    - port: 80
      nodePort: 30080
```

3. Wait until **Workloads** shows *2 of 2*.
4. Open the **Ports** tab. Type `30080` as the port in the server and press **Open port**.
5. Press **Open**.

@fig kubernetes | Two copies of the website, both ready.

## See it repair itself

Under **Pods**, press **Delete** on one pod, then **Really delete**. Kubernetes starts a new one within seconds, because you asked for two.

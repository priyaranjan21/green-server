"use strict";
{
  // Tauri can do this earlier, but then the terminal library can't set itself up.
  Object.freeze(Object.prototype);
  const { invoke, Channel } = window.__TAURI__.core;
  const page = document.getElementById("page");
  const rail = document.getElementById("rail");
  const toast = document.getElementById("toast");

  // Everything shown comes from the engine. Null means "not known", and is drawn as a dash.
  const S = {
    host: null, images: [], servers: null, next: null, asking: null, fatal: null, id: null, tab: "overview", busy: new Set(), sure: null,
    parts: null, partsTrouble: null, runtime: null, boxes: [], listed: false, pictures: [], cluster: null, ports: [], log: [], screen: "", samples: [], stats: null,
    trouble: null, form: null, output: null, listing: null, doc: null, going: null, project: null, draft: null, setup: null, live: [], names: {}, sharing: null, providers: [],
    backups: [], place: null, restoring: null, leaving: null, sizes: [], copied: null, power: null, plan: [], signIn: null, support: {},
  };
  const server = () => S.servers?.find((one) => one.id === S.id);
  const running = () => server()?.state === "running";
  const installed = (name) => S.parts?.some((part) => part.name === name && part.installed && !part.installing);
  const problem = (error) => (typeof error === "object" && error ? error : { code: "UNKNOWN", message: String(error), detail: null });

  /* Messages */
  let hide;
  function say(message, detail, bad) {
    clearTimeout(hide);
    // Hidden first, so the entrance plays again for a new message.
    toast.hidden = true;
    toast.className = bad ? "bad" : "";
    draw(toast, html`${icon(bad ? "circle-alert" : "circle-check")}<strong>${message}</strong><button data-act="dismiss" aria-label="Close message">${icon("x")}</button>${detail ? html`<pre class="detail">${detail}</pre>` : ""}`);
    requestAnimationFrame(() => { toast.hidden = false; });
    // Errors stay until they are read.
    if (!bad) hide = setTimeout(() => { toast.hidden = true; }, 5000);
  }
  const complain = (error) => { const { message, detail } = problem(error); say(message, detail, true); };
  const note = (kind, picture, content) => html`<div class="note ${kind}">${icon(picture)}<div>${content}</div></div>`;
  // Parts of the engine that are still being built say so. That is news, not a fault.
  const trouble = (error) => (error.code === "not_ready"
    ? note("", "clock", html`<strong>This part is still being built</strong><p>The screen is ready. It starts working when the engine supports it (${error.detail}).</p>`)
    : note("bad", "triangle-alert", html`<strong>${error.message}</strong>${error.detail ? html`<pre class="detail">${error.detail}</pre>` : ""}`));

  /* Shared pieces */
  const STATES = { creating: "Being created", stopped: "Asleep", starting: "Waking up", running: "Running", stopping: "Shutting down", failed: "Failed", copying: "Backing up" };
  const dot = (state) => (state === "running" || state === "failed" ? state : state === "stopped" ? "" : "wait");
  const light = (kind, text) => html`<span class="state"><i class="dot ${kind}"></i>${text}</span>`;
  const threads = (n) => `${n} ${n === 1 ? "thread" : "threads"}`;
  const busy = (key) => (S.busy.has(key) ? new Markup("disabled") : "");
  const badge = (picture) => html`<span class="badge">${icon(picture)}</span>`;
  const intro = (picture, title, text) => html`<div class="intro">${badge(picture)}<div><h2>${title}</h2><p>${text}</p></div></div>`;
  const blank = (picture, title, text) => html`<div class="blank">${icon(picture)}<strong>${title}</strong><span>${text}</span></div>`;
  // A step that destroys something asks once more on the same button.
  const risky = (key, label, sure, act, data, picture = "trash-2") => {
    const extra = Object.entries(data).map(([name, value]) => html` data-${new Markup(name)}="${value}"`);
    return html`<button type="button" class="${S.sure === key ? "danger" : ""}" data-act="sure" data-sure="${key}" data-then="${act}"${extra} ${busy(key)}>${icon(picture)}${S.sure === key ? sure : label}</button>`;
  };
  const wake = (big) => server().state !== "stopped" ? "" : html`<button class="go ${big ? "big" : ""}" data-act="power" data-action="start" ${busy("power")}>${icon("play")}Start server</button>`;
  const asleep = (what) => html`<div class="blank">${icon("power")}<strong>Your server is ${STATES[server().state].toLowerCase()}</strong><span>It has to be running before you can ${what}.</span>${server().state === "stopped" ? wake() : ""}</div>`;
  const copy = (text) => html`<button class="text" data-act="copy" data-text="${text}" aria-label="Copy ${text}">${icon("copy")}Copy</button>`;
  const table = (heads, rows, none) => (rows.length
    ? html`<div class="scroll"><table><thead><tr>${heads.map((head) => html`<th>${head}</th>`)}</tr></thead><tbody>${rows}</tbody></table></div>`
    : html`<p class="soft">${none}</p>`);
  // An open bar means "working, but the length is not known".
  const progress = (value, label) => {
    const known = value !== null && value !== undefined;
    return html`<div class="field"><span>${label}${known ? ` ${Math.round(value * 100)}%` : ""}</span><div class="track ${known ? "" : "open"}" role="progressbar" ${known ? html`aria-valuenow="${Math.round(value * 100)}"` : ""}><i data-width="${known ? value * 100 : ""}"></i></div></div>`;
  };
  const facts = (list) => html`<dl class="facts">${list.map(([picture, name, content, wide]) => html`<div class="${wide ? "wide" : ""}">${icon(picture)}<dt>${name}</dt><dd>${content}</dd></div>`)}</dl>`;

  /* Left side */
  const LOGO = new Markup('<svg width="32" height="32" viewBox="0 0 32 32" aria-hidden="true"><path d="M7 14h18v11a3 3 0 0 1-3 3H10a3 3 0 0 1-3-3z" fill="#34c77b"/><path d="M14.700 4a2 2 0 0 1 2.600 0l11.200 9.600c1.200 1 .5 2.900-1 2.900h-23c-1.500 0-2.200-1.900-1-2.900z" fill="#fff"/><path d="M11.700 25.600c-1-5 2.600-7.900 9.300-7.900.5 6.200-2.300 8.900-6.300 8.900-1.200 0-2.300-.4-3-1z" fill="#0c3324"/><path d="M12.200 25.800c1.700-2.600 3.500-4.100 6-5.300" stroke="#34c77b" stroke-width=".9" stroke-linecap="round" fill="none"/></svg>');
  function drawRail() {
    const { host } = S;
    draw(rail, html`<div class="brand">${LOGO}Green Server<button data-act="about" aria-label="About Green Server" title="About Green Server" aria-haspopup="dialog">${icon("info")}</button></div>
      <nav class="places" aria-label="Servers">${S.servers?.length ? html`<p>Your servers</p>${S.servers.map((one) => html`<button data-act="select" data-id="${one.id}" ${one.id === S.id ? html`aria-current="page"` : ""}><i class="dot ${dot(one.state)}"></i><span>${one.name}</span></button>`)}
        <button class="add" data-act="select" data-id="" ${S.id === null ? html`aria-current="page"` : ""}>${icon("plus")}<span>Add a server</span></button>` : ""}</nav>
      ${host ? html`<div class="pc"><strong>This computer</strong><span>${icon("cpu")}${host.cpu_model ?? "Processor not known"}</span><span>${icon("memory-stick")}${mib(host.memory_mib)} memory</span><span>${icon("hard-drive")}${mib(host.free_disk_mib)} free on disk</span></div>` : ""}`);
  }

  /* New server */
  const limits = () => {
    const memory = S.host.memory_mib, disk = Math.min(2048, Math.floor((S.host.free_disk_mib ?? 0) / 1024));
    // Windows needs some memory of its own, so the largest choice always leaves 2 GB.
    return { cores: S.host.cores ?? 1, memory: Math.max(1024, Math.floor((memory - 2048) / 512) * 512), disk: Math.max(10, disk - 5) };
  };
  const share = (part) => {
    const max = limits();
    return { vcpus: Math.max(1, Math.round(max.cores * part)), memory_mib: Math.min(max.memory, Math.max(1024, Math.round((S.host.memory_mib * part) / 512) * 512)) };
  };
  // Three ways to split this computer. Personal gives everything back to the user.
  const MODES = [["hosting", "rocket", "Hosting", "The server gets more. Good while others use it."], ["balanced", "scale", "Balanced", "Both run well. Good for every day."], ["personal", "monitor", "Personal", "Every server sleeps, and this computer is all yours."]];
  const awake = () => S.servers.filter((one) => ["running", "starting"].includes(one.state));
  // Hosting promises more. When memory is short it could offer less than the server has, so it is off then.
  const sizeOf = (mode) => S.sizes.find((one) => one.mode === mode && !(mode === "hosting" && one.memory_mib < server().memory_mib));
  const fits = (one, size) => size.vcpus === one.vcpus && size.memory_mib === one.memory_mib;
  const modeOf = (one) => (one.state === "stopped" && !awake().length ? "personal" : S.sizes.find((size) => fits(one, size))?.mode);
  function modes(one) {
    const now = modeOf(one), asked = MODES.find(([key]) => key === S.asking), others = awake().map((each) => each.name);
    const size = asked && sizeOf(asked[0]);
    return html`<section class="block" data-key="modes"><h2>Who gets this computer?</h2><div class="actions modes">${MODES.map(([key, picture, label, text]) => { const wanted = sizeOf(key); return html`<button data-act="mode" data-mode="${key}" aria-pressed="${key === now}" ${key === "personal" || wanted ? busy("mode") : new Markup("disabled")}>${badge(picture)}<span>${label}</span><span>${text}</span>${wanted ? html`<small>${threads(wanted.vcpus)}, ${mib(wanted.memory_mib)} memory</small>` : key === "personal" ? "" : html`<small>Needs more free memory</small>`}</button>`; })}</div>
      ${asked ? note("", asked[1], html`<strong>${size ? `Switch ${one.name} to ${asked[2]}?` : `Stop ${others.join(" and ")}?`}</strong><p>${size ? `It restarts with ${threads(size.vcpus)} and ${mib(size.memory_mib)} of memory. ${one.boot_seconds ? `The last start took ${Math.round(one.boot_seconds)} seconds. ` : ""}Apps are away until then, and public links close.` : "Everything on their disks is kept. Their apps are away, and public links close, until you start them again."}</p><div class="row"><button class="go" data-act="mode-go">${icon("check")}${size ? "Restart and switch" : "Stop now"}</button><button data-act="mode-no">Not now</button></div>`) : ""}</section>`;
  }
  const SHARES = [[0.3, "monitor", "Keep my computer fast"], [0.6, "server", "Give the server more"]];
  function sizeFields(size, least = 10) {
    const max = limits();
    const slider = (picture, key, label, value, low, high, step, text) => html`<div class="field"><div class="row between"><label for="${key}">${icon(picture)}${label}</label><output>${text(value)}</output></div>
      <input type="range" id="${key}" data-size="${key}" min="${low}" max="${Math.max(low, high)}" step="${step}" value="${value}"></div>`;
    return html`<div class="sizes"><div class="row">${SHARES.map(([part, picture, label]) => {
      const wanted = share(part);
      return html`<button type="button" data-act="preset" data-part="${part}" aria-pressed="${wanted.vcpus === size.vcpus && wanted.memory_mib === size.memory_mib}">${icon(picture)}${label}</button>`;
    })}</div>
      ${slider("cpu", "vcpus", "Processor threads", size.vcpus, 1, max.cores, 1, (n) => `${n} of ${max.cores}`)}
      ${slider("memory-stick", "memory_mib", "Memory", size.memory_mib, 1024, max.memory, 512, (n) => `${mib(n)} of ${mib(S.host.memory_mib)}`)}
      ${slider("hard-drive", "disk_gib", "Disk space, at most", size.disk_gib, least, Math.max(least, max.disk), 1, (n) => `${n} GB`)}</div>`;
  }
  // The engine's web filter decides this. Keep the words in step with what it lets through.
  const INTERNET = "Lets the server use public websites and download software while Green Server is open. It can’t reach this computer or your home devices this way. Programs in containers can use it too. Other traffic, such as ping, stays blocked.";

  // One thing to fetch before the first server: what it is, how big, and how far along.
  function getCard(picture, title, about, one, act, stop) {
    const { have, active, received, total, error } = one;
    return html`<div class="get">${badge(picture)}<div><strong>${title}</strong><p class="soft">${about}</p></div>
      ${have ? html`<span class="have">${icon("circle-check")}Ready</span>` : active ? html`<button type="button" data-act="${stop}" ${busy(stop)}>${icon("x")}Cancel</button>` : html`<button type="button" class="go" data-act="${act}" ${busy(act)}>${icon("download")}Download</button>`}
      ${active ? html`<div class="wide">${progress(total ? received / total : null, total ? `${size(received)} of ${size(total)},` : "Starting the download")}</div>` : ""}${error ? html`<div class="wide">${trouble(error)}</div>` : ""}</div>`;
  }
  function setupPage() {
    const { host, images, setup } = S;
    S.draft ??= { ...share(0.3), disk_gib: Math.min(32, limits().disk) };
    const image = images.find((one) => one.id === S.form?.image) ?? images[0];
    const problems = host.problems.filter((one) => one.code !== "backend_missing");
    const roomy = host.memory_mib >= 3500 && (host.free_disk_mib ?? 0) >= 15 * 1024;
    const ready = !problems.length, parts = Boolean(host.backend && image?.downloaded);
    const step = !ready ? 1 : !parts ? 2 : 3;
    const mark = (n) => (n < step ? html`<span class="mark">${icon("check")}</span>` : html`<span class="mark">${n}</span>`);
    const kind = (n) => (n < step ? "done" : n === step ? "now" : "");
    const check = (good, title, text) => html`<div class="${good ? "yes" : good === null ? "" : "no"}">${icon(good ? "circle-check" : good === null ? "info" : "circle-x")}<dt>${title}</dt><dd>${text}</dd></div>`;
    const hardware = { on: true, off: false }[host.virtualization] ?? null;
    return html`<div data-key="setup">${scene("awake", html`<h2>${S.servers.length ? "Add another server" : "Turn this computer into a server"}</h2>
        <p>A server is a computer that runs websites, games and databases for you. Green Server makes one that lives inside this PC, with its own Linux system and its own disk. Windows keeps working as usual.</p>`, [1, 2, 3].map(() => html`<div class="room empty"></div>`))}
      <div class="page"><ol class="steps">
      <li class="${kind(1)}">${mark(1)}<div><h2>Check this computer</h2><dl class="checks">
        ${check(true, "System", host.os ?? host.edition ?? "Not known")}
        ${check(hardware, "Can run virtual machines", { true: "Yes", false: "Turned off", null: "Windows doesn’t say" }[hardware])}
        ${check(host.hypervisor_platform, "Windows allows it", host.hypervisor_platform ? "Yes" : "Not yet")}
        ${check(host.memory_mib >= 3500, "Memory", mib(host.memory_mib))}
        ${check((host.free_disk_mib ?? 0) >= 15 * 1024, "Free disk space", mib(host.free_disk_mib))}
        ${check(true, "Processor", host.cores ? threads(host.cores) : "–")}</dl>
        ${problems.map((one) => note("bad", "triangle-alert", html`<strong>${one.message}</strong><p>${one.fix}</p>${one.needs_admin || one.needs_restart ? html`<p class="soft">Needs ${[one.needs_admin && "an administrator", one.needs_restart && "a restart"].filter(Boolean).join(" and ")}.</p>` : ""}<button data-act="recheck" ${busy("recheck")}>${icon("refresh-cw")}Check again</button>`))}
        ${roomy ? "" : note("", "info", html`<strong>This computer is a tight fit</strong><p>A small server may work, but it can slow Windows down.</p>`)}</div></li>
      <li class="${kind(2)}">${mark(2)}<div><h2>Get the two parts it needs</h2>
        ${getCard("layers", "QEMU, the engine", "The free program that runs virtual machines. About 329 MB, kept in Green Server’s own folder. Nothing is installed in Windows.", { have: Boolean(host.backend), active: setup?.active, received: setup?.received_bytes, total: setup?.total_bytes, error: setup?.error }, "engine-get", "engine-stop")}
        ${image ? getCard("package", `${image.name} ${image.version}`, `The free Linux system your server runs. About ${mib(image.download_mib)}, downloaded once.`, { have: image.downloaded, active: image.downloading, received: image.received_bytes, total: image.download_bytes, error: image.error }, "download", "download-stop") : html`<p class="soft">No systems are available yet.</p>`}</div></li>
      <li class="${kind(3)}">${mark(3)}<div class="${step < 3 ? "later" : ""}"><h2>Create your server</h2>
        <form class="panel" data-form="create"><div class="field"><label for="name">Give it a name</label><input id="name" value="my-server" maxlength="40" pattern="[a-z0-9]([a-z0-9\\-]*[a-z0-9])?" title="Small letters, numbers and dashes" required spellcheck="false" autocomplete="off"></div>
          ${images.length > 1 ? html`<div class="field"><label for="image">System</label><select id="image" data-image>${images.map((one) => html`<option value="${one.id}">${one.name} ${one.version}</option>`)}</select></div>` : ""}
          ${sizeFields(S.draft)}
          <div class="field"><label class="check"><input type="checkbox" id="internet">Give the server web access</label><span class="soft">Needed to install Docker, Podman or Kubernetes. ${INTERNET}</span></div>
          <div class="row"><button class="go big" ${step < 3 ? new Markup("disabled") : busy("create")}>${icon("rocket")}Create server</button><span class="soft">${step === 1 ? "Finish step 1 first." : step === 2 ? "Finish step 2 first." : "You can change the size later."}</span></div></form></div></li></ol>${S.backups.length ? html`<section class="block"><h2>Or bring back a server from a backup</h2>${S.backups.map(backupCard)}<p class="soft">${MISSING}</p></section>` : ""}${support()}</div></div>`;
  }

  /* One server */
  const supportButtons = () => html`${S.support.donate ? html`<button data-act="support" data-page="donate">${icon("heart")}Support this project</button>` : ""}${S.support.guide ? html`<button data-act="support" data-page="guide">${icon("external-link")}Read the guide</button>` : ""}${S.support.code ? html`<button data-act="support" data-page="code">${icon("external-link")}See the code on GitHub</button>` : ""}`;
  const support = () => html`<section class="block" data-key="support"><h2>About Green Server</h2><p class="lead">See what Green Server does with your data${S.support.donate ? ", or help keep it going" : ""}.</p><div class="row">${supportButtons()}<button data-act="about" data-page="privacy" aria-haspopup="dialog">${icon("shield-check")}Privacy policy</button></div></section>`;
  const TABS = [["overview", "Overview", "layout-dashboard"], ["terminal", "Terminal", "square-terminal"], ["containers", "Apps", "boxes"], ["kubernetes", "Kubernetes", "ship-wheel"], ["files", "Files", "folder"], ["network", "Ports", "waypoints"], ["backups", "Backups", "archive"], ["logs", "Logs", "scroll-text"], ["settings", "Settings", "settings"]];
  function serverTop(one) {
    const power = one.state === "running" ? html`<button data-act="power" data-action="stop" ${busy("power")}>${icon("square")}Stop</button>` : one.state === "stopped" ? wake() : "";
    return html`<header class="top"><div class="row"><h1>${one.name}</h1><span class="pill"><i class="dot ${dot(one.state)}"></i>${STATES[one.state] ?? one.state}</span></div>
      <div class="row">${power}${["starting", "running", "stopping"].includes(one.state) ? risky("kill", "Force off", "Cut the power now", "power", { action: "kill" }, "power") : ""}</div></header>
      <div class="tabs" role="tablist">${TABS.map(([key, name, picture]) => html`<button role="tab" data-act="tab" data-tab="${key}" aria-selected="${S.tab === key}">${icon(picture)}${name}</button>`)}</div>`;
  }

  // The graph holds only samples measured while this window was open.
  function meter(picture, label, key, top, text, rest) {
    const now = S.samples.at(-1)?.[key];
    const span = Math.max(20, S.samples.length);
    const points = S.samples.map((sample, i) => [i + span - S.samples.length, sample[key]]).filter(([, value]) => value !== null)
      .map(([x, value]) => `${x},${(38 - Math.min(1, value / top) * 35).toFixed(1)}`);
    return html`<div class="meter"><span class="name">${icon(picture)}${label}</span><strong>${now === null || now === undefined ? "–" : text(now)} <small>${rest}</small></strong>
      <svg class="graph" viewBox="0 0 ${span - 1} 40" preserveAspectRatio="none" aria-hidden="true">${points.length > 1 ? html`<polygon points="${points[0].split(",")[0]},40 ${points.join(" ")} ${span - 1},40"/><polyline points="${points.join(" ")}"/>` : ""}</svg></div>`;
  }
  const sshCommand = (one) => (one.ssh_port && one.ssh_key ? `ssh -i "${one.ssh_key}" -p ${one.ssh_port} ${one.ssh_user}@127.0.0.1` : null);
  const DOINGS = [["containers", "boxes", "Run an app", "Websites, databases and games."], ["terminal", "square-terminal", "Type commands", "Talk to Linux directly."], ["files", "folder", "Work with files", "Open, edit or copy a project in."], ["network", "waypoints", "Open an app in my browser", "Let this computer reach it."]];
  function overview(one) {
    const on = one.state === "running", live = S.boxes.filter((box) => box.state === "running"), ssh = sshCommand(one);
    const [title, text] = {
      creating: ["Building your server", "This takes a moment."], starting: ["Your server is waking up", "Linux is starting, just like a real computer."], running: ["Your server is running", live.length ? `${live.length} ${live.length === 1 ? "app is" : "apps are"} running. Each lit window is one app.` : !S.listed ? "Looking for your apps." : "It’s ready for its first app. Each window in the house is a place for one."],
      stopping: ["Your server is shutting down", "Apps are closing and files are being saved."], copying: ["Your server is being backed up", "Its apps are away until the copy is done and checked."], stopped: ["Your server is asleep", "It uses no memory or processor now. Its files are kept."], failed: ["Your server couldn’t be made", "The reason is below. You can delete it in Settings and try again."],
    }[one.state];
    const room = (box) => html`<button class="room" data-key="${box.id}" data-act="tab" data-tab="containers">${icon(appIcon(box.image))}<span>${box.name}</span><small>${box.image.split("/").at(-1)}</small></button>`;
    const rooms = live.slice(0, live.length > 6 ? 5 : 6).map(room);
    if (live.length > 6) rooms.push(html`<button class="room" data-key="more" data-act="tab" data-tab="containers">${live.length - 5} more</button>`);
    while (on && rooms.length < 6) rooms.push(html`<button class="room empty" data-key="empty" data-act="tab" data-tab="containers">${icon("plus")}Add an app</button>`);
    while (rooms.length < 6) rooms.push(html`<div class="room dark" data-key="dark"></div>`);
    return html`<div data-key="overview">${scene(on ? "awake" : one.state === "stopped" || one.state === "failed" ? "asleep" : "waking", html`<h2>${title}</h2><p>${text}</p>
        ${dot(one.state) === "wait" ? progress(null, { creating: "Preparing its disk", starting: one.boot_seconds === null ? "The first start can take a few minutes. Linux is setting itself up" : "Waiting for Linux to accept a login", stopping: "Asking Linux to shut down", copying: "Copying the disk, then comparing the copy with it" }[one.state]) : ""}
        ${on ? html`<div class="meters">${meter("cpu", "Processor", "cpu_percent", 100, (n) => `${Math.round(n)}%`, `of ${threads(one.vcpus)}`)}${meter("memory-stick", "Memory", "memory_used_mib", one.memory_mib, mib, `of ${mib(one.memory_mib)}`)}</div>` : one.state === "stopped" ? (["power", "next", "mode"].some((key) => S.busy.has(key)) ? progress(null, "Getting ready. This can take 20 seconds while Windows frees memory") : html`<div>${wake(true)}</div>`) : ""}`, rooms)}
      <div class="page">${one.error ? trouble(one.error) : ""}${S.trouble && S.trouble.code !== "not_ready" ? trouble(S.trouble) : ""}
        ${on ? html`<section class="block"><h2>What would you like to do?</h2><div class="actions">${DOINGS.map(([tab, picture, label, about]) => html`<button data-act="tab" data-tab="${tab}">${badge(picture)}<span>${label}</span><span>${about}</span></button>`)}</div></section>
        <section class="block"><h2>Tools in this server</h2>${partCards()}</section>` : ""}
        ${["running", "stopped"].includes(one.state) ? modes(one) : ""}
        <section class="block"><h2>Details</h2>${facts([["package", "System", (({ name, version } = { name: one.image, version: "" }) => `${name} ${version}`)(S.images.find((image) => image.id === one.image))], ["layers", "Size", `${threads(one.vcpus)}, ${mib(one.memory_mib)} memory, ${one.disk_gib} GB disk`],
          ["globe", "Web access", one.internet ? "On" : "Off"], ["clock", "Last start took", one.boot_seconds === null ? "–" : `${Math.round(one.boot_seconds)} seconds`], ["hard-drive", "Disk used", mib(S.stats?.disk_used_mib)], ["arrow-down", "Received", size(S.stats?.net_rx_bytes)], ["arrow-up", "Sent", size(S.stats?.net_tx_bytes)],
          ["key-round", "Connect with SSH from this computer", ssh ? html`<span class="row"><code>${ssh}</code>${copy(ssh)}</span>` : "–", true]])}</section></div></div>`;
  }
  const PARTS = { docker: ["Docker", "Runs apps in containers. The usual choice.", "container"], podman: ["Podman", "Like Docker, without a background service.", "boxes"], k3s: ["Kubernetes (k3s)", "Keeps many apps running and restarts the ones that fail.", "ship-wheel"] };
  // The program can be there before its service runs, so it counts as installed when the work has ended.
  function partCard({ name, installed, version, installing, error }) {
    const has = installed && !installing;
    const [title, about, picture] = PARTS[name] ?? [name, "", "package"];
    return html`<div>${badge(picture)}<h3>${title}</h3>${has ? html`<code>${version ?? "Installed"}</code>` : html`<p class="soft">${about}</p>`}
      ${error ? trouble(error) : ""}${has ? "" : installing ? progress(null, "Installing, a few minutes") : !server().internet ? html`<button data-act="tab" data-tab="settings">${icon("globe")}Needs web access</button>` : html`<button data-act="install" data-name="${name}" ${busy(`install-${name}`)}>${icon("download")}Install</button>`}</div>`;
  }
  const partCards = (names) => (S.parts ? html`<div class="tools">${S.parts.filter((part) => !names || names.includes(part.name)).map(partCard)}</div>` : S.partsTrouble ? trouble(S.partsTrouble) : html`<p class="soft">Checking what is installed…</p>`);

  const terminal = () => html`<section class="page fill" data-key="terminal"><div class="row between">${intro("square-terminal", "Terminal", "Type a command and press Enter to control Linux. New here? Try ls to list files, or free -h to see memory.")}
    ${running() ? html`<div class="row">${shells.size > 1 ? html`<div class="seg">${[...shells].map(([key, one], i) => html`<button data-act="shell" data-shell="${key}" aria-pressed="${key === shown}">${icon("terminal")}${i + 1}${one.ended ? " (ended)" : ""}</button>`)}</div>` : ""}
      <button data-act="shell-new">${icon("plus")}New tab</button>${shown ? html`<button data-act="shell-close">${icon("x")}Close tab</button>` : ""}</div>` : ""}</div>
    ${running() ? html`${S.shellTrouble ? trouble(S.shellTrouble) : ""}<div id="terms" data-keep></div>` : asleep("type commands")}</section>`;

  const output = () => (S.output ? html`<section class="block"><div class="row between"><h2>${S.output.title}</h2><div class="row"><button data-act="output-again">${icon("refresh-cw")}Refresh</button><button data-act="output-close">${icon("x")}Close</button></div></div><pre class="out" id="output">${S.output.text || "Nothing has been written yet."}</pre></section>` : "");
  // Each preset only fills in the form. The user still reads it and presses Run.
  // Luanti is an open source block building game. The first start installs it from Ubuntu's own packages.
  const GAME = 'sh -c "test -x /usr/games/minetestserver || { apt-get update && apt-get install -y --no-install-recommends minetest-server; }; echo ipv6_server=false > /tmp/game.conf; exec /usr/games/minetestserver --config /tmp/game.conf --gameid minetest_game --worldname world"';
  // Browsers must ask for the newest page each time. Otherwise a page that another app showed at this address can stay.
  const NGINX = `sh -c "echo 'add_header Cache-Control no-cache;' > /etc/nginx/conf.d/newest.conf && exec nginx -g 'daemon off;'"`;
  const PRESETS = [["globe", "Empty website", { image: "nginx:alpine", name: "website", ports: "8080:80", command: NGINX }], ["database", "Database", { image: "postgres:17-alpine", name: "database", ports: "5432:5432", volumes: "database:/var/lib/postgresql/data", secret: "POSTGRES_PASSWORD" }], ["zap", "Fast storage", { image: "redis:7-alpine", name: "redis", ports: "6379:6379", volumes: "redis:/data" }], ["activity", "Uptime monitor", { image: "louislam/uptime-kuma:1", name: "monitor", ports: "3001:3001", volumes: "monitor:/app/data" }], ["gamepad-2", "Block game", { image: "ubuntu:24.04", name: "block-game", ports: "30000:30000/udp", volumes: "block-game:/root/.minetest", command: GAME, slow: true }]];
  // Projects this window knows how to run. Each only fills in the form, like the examples above.
  // PORT tells the program which port to use, and the project's folder is shared with its container.
  const slug = (path) => path.split("/").at(-1).toLowerCase().replace(/[^a-z0-9_.-]+/g, "-").replace(/^[^a-z0-9]+/, "") || "project";
  const has = (listing, name) => listing.entries.some((one) => !one.folder && one.name === name);
  const first = (listing, names) => names.find((name) => has(listing, name));
  const NODE = ["server.js", "index.js", "app.js", "main.js"], PYTHON = ["main.py", "app.py", "server.py", "bot.py"];
  const kindOf = (listing) => (has(listing, "package.json") || first(listing, NODE) && !has(listing, "index.html") ? "Node.js" : first(listing, ["manage.py", ...PYTHON]) ? "Python" : has(listing, "index.html") ? "website" : null);
  function recipe(listing, manifest) {
    const { path } = listing, name = slug(path), kind = kindOf(listing);
    if (kind === "website") return { image: "nginx:alpine", name, ports: "8080:80", volumes: `${path}:/usr/share/nginx/html:ro`, command: NGINX };
    if (kind === "Node.js") {
      const main = typeof manifest?.main === "string" && has(listing, manifest.main.replace(/^\.\//, "")) ? manifest.main : first(listing, NODE);
      const start = manifest?.scripts?.start ? "npm start" : main ? `node ${main}` : null;
      if (!start) return null;
      const packages = Object.keys({ ...manifest?.dependencies, ...manifest?.devDependencies }).length;
      // Packages get their own volume, so the project's folder stays clean.
      return { image: "node:22-alpine", name, ports: "3000:3000", env: "PORT=3000\nHOST=0.0.0.0\nNODE_USE_ENV_PROXY=1\nNODE_OPTIONS=--disable-warning=UNDICI-EHPA", volumes: `${path}:/app${packages ? `\n${name}-packages:/app/node_modules` : ""}`, command: `sh -c "cd /app && ${packages ? "npm install --no-fund --no-audit && " : ""}${start}"` };
    }
    const django = has(listing, "manage.py");
    return { image: "python:3.13-slim", name, ports: "8000:8000", env: "PORT=8000\nHOST=0.0.0.0\nPYTHONUNBUFFERED=1\nPYTHONDONTWRITEBYTECODE=1", volumes: `${path}:/app`,
      command: `sh -c "cd /app && ${has(listing, "requirements.txt") ? "pip install --root-user-action=ignore -r requirements.txt && " : ""}${django ? "python manage.py runserver 0.0.0.0:8000" : `python ${first(listing, PYTHON)}`}"` };
  }
  const fillRun = ({ image, name, ports = "", env = "", volumes = "", command = "" }) => { for (const [id, text] of Object.entries({ image, name, ports, env, volumes, command })) document.getElementById(`c-${id}`).value = text; };
  // Another server, app or program may already use the usual port, so the next free one is filled in.
  async function withFreePort(filled) {
    const [host, rest] = filled.ports.split(":");
    if (rest.endsWith("/udp")) return filled;
    const boxes = await readBoxes(runtimes());
    let port = Number(host);
    for (;;) {
      port = await invoke("free_port", { from: port });
      if (!boxes.some((box) => new RegExp(`(^|[ :])${port}->`).test(box.ports))) return { ...filled, ports: `${port}:${rest}` };
      port += 1;
    }
  }
  // Words split at spaces, except inside quotes.
  const words = (text) => (text.match(/"[^"]*"|'[^']*'|\S+/g) ?? []).map((word) => word.replace(/^(["'])(.*)\1$/, "$2"));
  // The ports of one container that already lead to this computer.
  const onAir = (port) => S.live.some((one) => one.guest_port === port.guest_port && one.state !== "failed");
  const shareButton = (port, name) => (!forBrowser(port.guest_port, port.protocol) || onAir(port) ? "" : html`<button data-act="share" data-port="${port.guest_port}" data-name="${name}" ${busy(`share-${port.guest_port}`)}>${icon("radio-tower")}Go live</button>`);
  const doors = (box) => S.ports.filter((port) => new RegExp(`(^|[ :])${port.guest_port}->\\d+/${port.protocol}`).test(box.ports));
  // Databases and the login port. A browser can't open them, and they never belong on the internet.
  const PRIVATE = [22, 3306, 5432, 6379, 27017];
  const forBrowser = (port, protocol) => protocol !== "udp" && !PRIVATE.includes(port);
  const addressOf = (host, guest, protocol) => `${forBrowser(guest, protocol) ? "http://" : ""}127.0.0.1:${host}`;
  // Other ports get their address to copy, for a game or another program.
  const visit = (port, key) => (!forBrowser(port.guest_port, port.protocol) ? copy(addressOf(port.host_port, port.guest_port, port.protocol)) : html`<button data-act="visit" data-port="${port.host_port}" ${busy(`visit-${port.host_port}`)}>${icon("globe")}Open${key ? ` ${port.host_port}` : ""}</button>`);

  const appsIntro = intro("boxes", "Apps", "Apps run in containers: sealed boxes that hold a program and everything it needs. You can stop or remove one without touching the others.");
  function containers() {
    if (!running()) return html`<section class="page" data-key="apps-asleep">${appsIntro}${asleep("run apps")}</section>`;
    const usable = ["docker", "podman"].filter(installed);
    if (!usable.length) return html`<section class="page" data-key="no-runtime">${appsIntro}${S.parts ? html`<h3>Install one of these first</h3>` : ""}${partCards(["docker", "podman"])}</section>`;
    return html`<section class="page" data-key="containers"><div class="row between">${appsIntro}<div class="row">${usable.length > 1 ? html`<div class="seg">${usable.map((name) => html`<button data-act="runtime" data-name="${name}" aria-pressed="${S.runtime === name}">${PARTS[name][0]}</button>`)}</div>` : ""}
      <button class="${S.form?.run ? "" : "go"}" data-act="run-form">${S.form?.run ? html`${icon("x")}Cancel` : html`${icon("plus")}Run an app`}</button></div></div>
      ${S.trouble ? trouble(S.trouble) : ""}
      ${S.form?.run ? html`<form class="panel grid" data-form="run"><div class="wide"><strong>${S.form.project ? `Your ${S.form.project} project is filled in. Check it, then press Run` : "Start from an example, or fill it in yourself"}</strong>${S.form.project && S.form.project !== "website" ? html`<p class="soft">Your program must listen on the port in PORT, and on address 0.0.0.0 so it can be reached from outside its box.</p>` : ""}${S.form.project ? "" : html`<div class="presets">${PRESETS.map(([picture, label], i) => html`<button type="button" data-act="example" data-index="${i}">${icon(picture)}${label}</button>`)}</div><p class="soft">To show your own website or program, copy its folder in with Files and press Run there.</p>`}</div>
        <div><label for="c-image">Image</label><input id="c-image" required placeholder="nginx:alpine" spellcheck="false" autocomplete="off"><span class="soft">The packaged app to download</span></div>
        <div><label for="c-name">Name</label><input id="c-name" placeholder="website" spellcheck="false" autocomplete="off"><span class="soft">What you want to call it</span></div>
        <div><label for="c-ports">Ports</label><input id="c-ports" placeholder="8080:80" spellcheck="false" autocomplete="off"><span class="soft">Server port, then app port. Some games need /udp at the end</span></div>
        <details class="wide"><summary>More choices: variables, kept folders, command</summary><div class="grid"><div><label for="c-env">Variables</label><textarea id="c-env" placeholder="NAME=value" spellcheck="false" rows="3"></textarea><span class="soft">Settings, one per line</span></div>
        <div><label for="c-volumes">Kept folders</label><textarea id="c-volumes" placeholder="data:/var/lib/data" spellcheck="false" rows="3"></textarea><span class="soft">Volumes that survive removal</span></div>
        <div class="wide"><label for="c-command">Command</label><input id="c-command" spellcheck="false" autocomplete="off"><span class="soft">Optional. What to run instead of the app’s usual start</span></div></div></details>
        <label class="check wide"><input type="checkbox" id="c-restart" checked>Start again after a crash or a restart</label>
        <label class="check wide"><input type="checkbox" id="c-open" checked>Let this computer open its ports</label>
        <div class="wide row"><button class="go" ${busy("run")}>${S.busy.has("run") ? html`<span class="spin">${icon("refresh-cw")}</span>Downloading and starting…` : html`${icon("play")}Run`}</button></div></form>` : ""}
      ${S.boxes.some((box) => box.runtime === S.runtime) ? table(["Name", "State", "Ports", ""], S.boxes.filter((box) => box.runtime === S.runtime).map((box) => { const on = box.state === "running", key = `box-${box.id}`; return html`<tr data-key="${box.id}"><td class="name"><span class="state">${icon(appIcon(box.image))}${box.name}</span><small title="${box.image}">${box.image}</small></td><td>${light(on ? "good" : box.state === "exited" ? "" : "wait", box.status.replace("Less than a second", "1 second").replace(/About an? /, "1 "))}</td><td class="small"><code>${[...new Set(box.ports.split(", ").map((port) => port.replace(/^(0\.0\.0\.0|\[::\]|::):/, "").replace("->", " → ").replace("/tcp", "")))].join(", ")}</code></td>
        <td><div class="row">${on ? doors(box).map((port, i, all) => html`${visit(port, all.length > 1)}${shareButton(port, box.name)}`) : ""}<button data-act="box" data-name="${box.id}" data-action="${on ? "stop" : "start"}" ${busy(key)}>${icon(on ? "square" : "play")}${on ? "Stop" : "Start"}</button>${on ? html`<button data-act="box" data-name="${box.id}" data-action="restart" ${busy(key)}>${icon("rotate-cw")}Restart</button>` : ""}<button data-act="box-logs" data-name="${box.id}" data-title="${box.name}">${icon("scroll-text")}Logs</button>${risky(key, "Remove", "Really remove", "box", { name: box.id, action: "remove" })}</div></td></tr>`; }), "") : S.listed ? blank("container", "No apps yet", "Press Run an app and pick an example to start.") : S.trouble ? "" : progress(null, "Looking for your apps")}
      ${output()}
      ${S.pictures.length ? html`<section class="block"><h2>Downloaded images</h2>${table(["Image", "Size", "Made", ""], S.pictures.map((image) => html`<tr><td><code>${image.name}</code></td><td class="small">${image.size}</td><td class="small">${image.created}</td><td><div class="row">${risky(`box-${image.id}`, "Remove", "Really remove", "box", { name: image.id, action: "remove_image" })}</div></td></tr>`), "")}</section>` : ""}</section>`;
  }

  const SAMPLE = "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: 2\n  selector:\n    matchLabels: { app: web }\n  template:\n    metadata:\n      labels: { app: web }\n    spec:\n      containers:\n        - name: web\n          image: nginx:alpine\n          ports:\n            - containerPort: 80\n";
  const kubeIntro = intro("ship-wheel", "Kubernetes", "You say how many copies of an app you want, and Kubernetes keeps that many running. Best once you know containers.");
  // Kubernetes answers nobody for a while after it is installed or the server starts.
  const kubeTrouble = () => (!S.trouble ? "" : /refused|ServiceUnavailable|not ready/i.test(S.trouble.detail ?? "") ? html`${progress(null, "Kubernetes is starting")}<p class="soft">This usually takes a minute. The very first start downloads its parts and can take several. Keep Green Server open and web access on until it is done.</p>` : trouble(S.trouble));
  function kubernetes() {
    if (!running()) return html`<section class="page" data-key="kube-asleep">${kubeIntro}${asleep("use Kubernetes")}</section>`;
    if (!installed("k3s")) return html`<section class="page" data-key="no-k3s">${kubeIntro}${partCards(["k3s"])}</section>`;
    const { cluster } = S;
    if (!cluster) return html`<section class="page" data-key="kube-wait">${kubeIntro}${kubeTrouble() || progress(null, "Asking the cluster")}</section>`;
    const system = (one) => S.form?.system || one.namespace !== "kube-system";
    const act = (kind, one) => ({ kind, namespace: one.namespace, name: one.name });
    const key = (kind, one) => `${kind}/${one.namespace}/${one.name}`;
    const good = (pod) => (pod.phase === "Running" && pod.ready === pod.containers) || pod.phase === "Succeeded";
    return html`<section class="page" data-key="kubernetes"><div class="row between">${kubeIntro}<button class="${S.form?.apply ? "" : "go"}" data-act="apply-form">${S.form?.apply ? html`${icon("x")}Cancel` : html`${icon("plus")}Apply YAML`}</button></div>
      <div class="row between"><div class="row">${cluster.nodes.map((node) => html`<span class="pill"><i class="dot ${node.ready ? "good" : "failed"}"></i>${node.name}</span><code>${node.version}</code><span class="soft">${node.roles}</span>`)}</div>
      <label class="check"><input type="checkbox" data-system ${S.form?.system ? new Markup("checked") : ""}>Show Kubernetes’ own parts</label></div>
      ${kubeTrouble()}
      ${S.form?.apply ? html`<form class="panel" data-form="apply"><label for="yaml">Describe what you want in YAML</label><textarea id="yaml" rows="16" spellcheck="false">${`\n${SAMPLE}`}</textarea><div class="row"><button class="go" ${busy("apply")}>${icon("check")}Apply</button></div></form>` : ""}
      <section class="block"><h2>Workloads</h2><p class="lead">The apps you asked for, and how many copies are ready.</p>${table(["Name", "Kind", "Namespace", "Ready", ""], cluster.workloads.filter(system).map((one) => html`<tr><td class="name">${one.name}</td><td>${one.kind}</td><td>${one.namespace}</td><td class="small">${light(one.ready === one.wanted ? "good" : "wait", `${one.ready} of ${one.wanted}`)}</td>
        <td><div class="row">${[["minus", "Fewer", one.wanted - 1], ["plus", "More", one.wanted + 1]].map(([picture, label, n]) => html`<button data-act="scale" data-kind="${one.kind}" data-namespace="${one.namespace}" data-name="${one.name}" data-replicas="${n}" ${n < 0 ? new Markup("disabled") : busy(key(one.kind, one))}>${icon(picture)}${label}</button>`)}<button data-act="rollout" data-kind="${one.kind}" data-namespace="${one.namespace}" data-name="${one.name}">${icon("rotate-cw")}Restart</button>${risky(key(one.kind, one), "Delete", "Really delete", "kube-delete", act(one.kind, one))}</div></td></tr>`), "Nothing yet. Press Apply YAML to start with an example.")}</section>
      <section class="block"><h2>Pods</h2><p class="lead">The running copies themselves.</p>${table(["Name", "Namespace", "State", "Ready", "Restarts", ""], cluster.pods.filter(system).map((pod) => html`<tr><td class="name">${pod.name}</td><td>${pod.namespace}</td><td>${light(good(pod) ? "good" : /Err|BackOff|Failed|Evicted/.test(pod.phase) ? "failed" : "wait", pod.phase)}</td><td class="small">${pod.ready} of ${pod.containers}</td><td>${pod.restarts}</td>
        <td><div class="row"><button data-act="pod-logs" data-namespace="${pod.namespace}" data-name="${pod.name}">${icon("scroll-text")}Logs</button>${risky(key("pod", pod), "Delete", "Really delete", "kube-delete", act("pod", pod))}</div></td></tr>`), "No pods.")}</section>
      ${output()}
      <section class="block"><h2>Services</h2><p class="lead">Fixed addresses that lead to the pods.</p>${table(["Name", "Namespace", "Type", "Address", "Ports", ""], cluster.services.filter(system).map((one) => html`<tr><td class="name">${one.name}</td><td>${one.namespace}</td><td>${one.kind}</td><td><code>${one.address}</code></td><td><code>${one.ports}</code></td><td><div class="row">${one.name === "kubernetes" ? "" : risky(key("service", one), "Delete", "Really delete", "kube-delete", act("service", one))}</div></td></tr>`), "No services.")}</section></section>`;
  }

  const join = (folder, name) => `${folder.replace(/\/$/, "")}/${name}`;
  const filesIntro = intro("folder", "Files", "These files live inside the server, apart from your own. The server can’t open your Windows folders. It only gets copies you send.");
  function files() {
    if (!running()) return html`<section class="page" data-key="files-asleep">${filesIntro}${asleep("see its files")}</section>`;
    if (S.doc) return html`<section class="page fill" data-key="doc"><div class="row between"><div class="row">${icon("file-text")}<h2><code>${S.doc.path}</code></h2></div><div class="row"><button data-act="doc-close">${icon("x")}Close</button><button class="go" data-act="doc-save" ${busy("save")}>${icon("save")}Save</button></div></div>
      <textarea id="text" class="out tall" spellcheck="false" aria-label="File text">${`\n${S.doc.text}`}</textarea></section>`;
    const { listing, project } = S;
    if (!listing) return html`<section class="page" data-key="files-wait">${filesIntro}${S.trouble ? trouble(S.trouble) : progress(null, "Reading the folder")}</section>`;
    const parts = listing.path.split("/").filter(Boolean);
    return html`<section class="page ${S.going ? "going" : ""}" data-key="files"><div class="row between">${filesIntro}${project ? "" : html`<div class="row">${kindOf(listing) ? html`<button class="go" data-act="run-folder" ${busy("run-folder")}>${icon("play")}Run this ${kindOf(listing)}${kindOf(listing) === "website" ? "" : " app"}</button>` : ""}<button class="${kindOf(listing) ? "" : "go"}" data-act="choose" ${busy("choose")}>${icon("folder-input")}Copy a project in</button></div>`}</div>
      ${S.trouble ? trouble(S.trouble) : ""}
      ${project ? note("", "folder-input", html`<strong>${project.files.length} ${project.files.length === 1 ? "file" : "files"} will be copied (${size(project.total_bytes)})</strong><pre class="detail">${project.files.map(([name, bytes]) => `${name}  ${size(bytes)}`).join("\n")}</pre>
        ${project.skipped.length ? html`<details><summary>${project.skipped.length} left out</summary><p>Passwords, keys, links, hidden and rebuilt folders, and names with spaces or symbols are never copied.</p><pre class="detail">${project.skipped.join("\n")}</pre></details>` : ""}
        <form class="line" data-form="import"><div class="field"><label for="p-name">Folder name in the server</label><input id="p-name" value="${project.name}" required spellcheck="false" autocomplete="off"></div><button class="go" ${busy("import")}>${icon("copy")}Copy</button><button type="button" data-act="project-close">Cancel</button></form>`) : ""}
      <div class="crumbs"><button data-act="folder" data-path="/">${icon("server")}Server</button>${parts.map((part, i) => html`${icon("chevron-right")}<button data-act="folder" data-path="/${parts.slice(0, i + 1).join("/")}">${part}</button>`)}</div>
      ${listing.entries.length ? table(["Name", "Size", "Changed", "Owner", "Permissions", ""], listing.entries.map((one) => { const path = join(listing.path, one.name); return html`<tr data-key="${path}"><td class="name"><button class="text" data-act="${one.folder ? "folder" : "open"}" data-path="${path}">${icon(one.folder ? "folder" : "file-text")}${one.name}</button>${one.link ? html`<span class="soft">link</span>` : ""}</td><td class="small">${one.folder ? "" : size(one.size)}</td><td class="small">${when(one.modified)}</td><td>${one.owner}</td><td><code>${one.mode}</code></td>
        <td><div class="row">${parts.length ? risky(`file-${path}`, "Delete", "Really delete", "remove", { path }) : ""}</div></td></tr>`; }), "") : blank("folder-open", "This folder is empty", "Create a file below, or copy a project in.")}
      <form class="line" data-form="entry"><div class="field"><label for="e-name">New file or folder</label><input id="e-name" required placeholder="notes.txt" spellcheck="false" autocomplete="off"></div><button value="file">${icon("file-plus")}Create file</button><button value="folder">${icon("folder-plus")}Create folder</button></form></section>`;
  }

  const portsIntro = intro("waypoints", "Ports", "A port is a numbered door. Open one here and an app in the server answers in your browser. Only this computer can use it, not your home network or the internet.");
  function network(one) {
    if (!running()) return html`<section class="page" data-key="ports-asleep">${portsIntro}${asleep("open ports")}</section>`;
    const ssh = sshCommand(one);
    return html`<section class="page" data-key="network">${portsIntro}
      ${S.trouble ? trouble(S.trouble) : ""}
      <form class="panel line" data-form="publish"><div class="field"><label for="guest">Port the app uses in the server</label><input id="guest" type="number" min="1" max="65535" required placeholder="8080"></div><div class="field"><label for="hostport">Port on this computer</label><input id="hostport" type="number" min="1" max="65535" placeholder="The same"></div><div class="field"><label for="protocol">Kind</label><select id="protocol"><option value="tcp">Most apps (TCP)</option><option value="udp">Some games (UDP)</option></select></div><button class="go" ${busy("publish")}>${icon("plus")}Open port</button></form>
      <p class="soft">UDP ports answer only while Green Server is open. They open again by themselves the next time you start it.</p>
      ${S.ports.length ? table(["Address on this computer", "Leads to", ""], S.ports.map((port) => { const udp = port.protocol === "udp", link = addressOf(port.host_port, port.guest_port, port.protocol), key = `port-${port.protocol}-${port.host_port}`; return html`<tr data-key="${key}"><td class="name"><span class="state">${icon("monitor")}<code>${link}</code></span> ${copy(link)}</td><td><span class="state">${icon("arrow-right")}Server port <code>${port.guest_port}${udp ? "/udp" : ""}</code></span></td><td><div class="row">${forBrowser(port.guest_port, port.protocol) ? visit(port) : ""}${shareButton(port, airName(port.guest_port))}${risky(key, "Close", "Really close", "unpublish", { port: port.host_port, protocol: port.protocol }, "x")}</div></td></tr>`; }), "") : S.trouble ? "" : blank("waypoints", "No ports are open", "Apps in the server can’t be reached from here yet.")}
      ${ssh ? html`<section class="block"><h2>SSH</h2><p class="lead">For other tools on this computer that need to log in to the server.</p><div class="row"><code>${ssh}</code>${copy(ssh)}</div></section>` : ""}</section>`;
  }

  /* Backups */
  function backupCard(one) {
    const key = `backup-${one.id}`, { name } = one.settings, near = S.place?.drive && one.folder.slice(0, 2).toUpperCase() === S.place.drive;
    return html`<div class="panel" data-key="${key}"><div><h3>${name}, ${one.created}</h3><p class="soft">${size(one.bytes)}${near ? ", on the same drive as your servers" : ""} <code>${one.folder}</code></p></div>
      ${S.restoring === one.id ? html`<form class="line" data-form="restore"><div class="field"><label for="r-name">Name of the new server</label><input id="r-name" required maxlength="40" spellcheck="false" autocomplete="off" value="${name}-restored"></div><button class="go" ${busy("restore")}>${icon("check")}Restore</button><button type="button" data-act="restore-no">Not now</button></form><p class="soft">This makes a new server and leaves the old one alone. Its ports on this computer get new numbers, it has no public links, and it is signed out of every account. Its terminal still shows the old name.</p>`
        : html`<div class="row"><button data-act="restore" data-id="${one.id}" ${busy("restore")}>${icon("undo-2")}Restore as new</button>${risky(key, "Delete", "Delete for good", "backup-delete", { id: one.id })}</div>`}</div>`;
  }
  const MISSING = "Backups on a drive that isn’t connected are not in this list.";
  function backups(one) {
    const mine = S.backups.filter((each) => each.server === one.id), others = S.backups.filter((each) => each.server !== one.id), { place } = S;
    return html`<section class="page" data-key="backups">${intro("archive", "Backups", "A backup is a full copy of this server: its apps, databases and files.")}
      ${S.trouble ? trouble(S.trouble) : ""}${one.error ? trouble(one.error) : ""}
      ${place?.same_drive ? note("", "triangle-alert", html`<strong>Backups go to the same drive as your servers</strong><p>They help when you delete something by mistake. If the drive breaks, you lose both. Choose a folder on an external drive to be safe.</p>`) : ""}
      <div class="panel"><div class="row between"><div><h3>Where new backups go</h3><p class="soft"><code>${place?.folder ?? "–"}</code></p></div><div class="row"><button data-act="backup-place" ${busy("backup-place")}>${icon("folder")}Choose a folder</button>${place?.chosen ? html`<button data-act="backup-usual" ${busy("backup-place")}>${icon("undo-2")}Use the usual folder</button>` : ""}</div></div>
      <p class="soft">Backups are not encrypted. Anyone who can open this folder can read what is in the server.</p>
      ${one.state === "copying" ? html`${progress(S.copied && S.copied.percent < 100 ? S.copied.percent / 100 : null, S.copied?.step !== "checking" ? "Copying the disk" : S.copied.percent < 100 ? "Comparing the copy with the disk" : "Finishing the backup")}<div class="row"><button data-act="backup-stop" ${busy("backup-stop")}>${icon("x")}Cancel</button></div>`
        : html`<div class="row"><button class="go" data-act="backup" ${["running", "stopped"].includes(one.state) && !S.next ? busy("backup") : new Markup("disabled")}>${icon("archive")}Back up now</button><span class="soft">${S.next?.steps[0]?.[0] === "back_up" ? "Waiting for the server to shut down." : one.state === "running" ? "The server stops while it is copied, then starts again. Public links close." : "The server stays asleep."}</span></div>`}</div>
      <section class="block"><h2>Backups of ${one.name}</h2>${mine.length ? mine.map(backupCard) : html`<p class="soft">There are none yet.</p>`}<p class="soft">${MISSING}</p></section>
      ${others.length ? html`<section class="block"><h2>Backups of other servers</h2>${others.map(backupCard)}</section>` : ""}</section>`;
  }

  const logs = () => {
    const engine = S.form?.engine;
    const text = engine ? S.log.map((line) => html`<time>${line.time}</time>  ${line.source}  ${line.text}\n`) : S.screen;
    return html`<section class="page fill" data-key="logs"><div class="row between">${intro("scroll-text", "Logs", engine ? "What Green Server did to run this server." : "What the server printed while it started. Look here first when something goes wrong.")}
      <div class="seg"><button data-act="log-kind" aria-pressed="${!engine}">${icon("monitor")}Server screen</button><button data-act="log-kind" data-engine="yes" aria-pressed="${Boolean(engine)}">${icon("layers")}Engine</button></div></div>
      ${S.trouble ? trouble(S.trouble) : html`<pre class="out tall" id="log" data-key="${engine ? "engine" : "screen"}">${text.length ? text : "Nothing has been written yet."}</pre>`}</section>`;
  };

  // A server that signed in to a provider is a device in the user's account there, until it signs out.
  const accounts = (one) => one.accounts ?? [];
  function accountCard(id) {
    const { name, devices } = S.providers.find((one) => one.id === id) ?? { name: id }, key = `account-${id}`;
    return html`<div class="panel" data-key="${key}"><h3>${name}</h3><p class="soft">This server is a device in your ${name} account, or was about to become one.</p>
      <div class="row">${running() ? html`<button data-act="sign-out" data-provider="${id}" ${busy(key)}>${icon("power")}Sign out</button>` : server().state === "stopped" ? html`${wake()}<span class="soft">It has to be running to sign out.</span>` : ""}</div>
      ${devices ? html`<details><summary>I’ll remove it myself</summary><div class="grid"><p class="wide">Remove this server on ${name}’s own page. Then come back and confirm.</p><div class="wide row"><button data-act="page" data-provider="${id}" data-page="devices">${icon("external-link")}Open ${name}</button>${risky(key, "I removed it", "Yes, it is removed", "forget", { provider: id }, "check")}</div></div></details>` : ""}</div>`;
  }

  /* Schedule and power */
  const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
  const clock = (minutes) => `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
  const minutes = (text) => { const [hour, minute] = text.split(":").map(Number); return hour * 60 + minute; };
  // The next start or stop, counted in minutes from Monday 00:00.
  function nextEvent(plan) {
    const now = new Date(), week = 7 * 1440, at = ((now.getDay() + 6) % 7) * 1440 + now.getHours() * 60 + now.getMinutes();
    const events = plan.flatMap(({ day, start, stop }) => [["Starts", day * 1440 + start], ["Stops", day * 1440 + stop + (stop <= start ? 1440 : 0)]]);
    const [what, time] = events.map(([what, time]) => [what, (time - at - 1 + 2 * week) % week + 1 + at]).sort((a, b) => a[1] - b[1])[0];
    return `${what} next on ${DAYS[Math.floor(time / 1440) % 7]}${time - at > 6 * 1440 ? " next week" : ""} at ${clock(time % 1440)}.`;
  }
  const planner = (one) => html`<section class="block" data-key="plan"><h2>Schedule</h2><p class="lead">Start and stop ${one.name} by itself. This works while Green Server is open, also in the background. Public links stay off until you turn them on.</p>
      ${S.plan.length ? html`<p>${icon("clock")} ${nextEvent(S.plan)}</p>` : ""}
      ${S.plan.length ? table(["Day", "Starts", "Stops", ""], S.plan.map(({ day, start, stop }, index) => html`<tr data-key="slot-${day}-${start}"><td class="name">${DAYS[day]}</td><td>${clock(start)}</td><td>${clock(stop)}${stop <= start ? " the next day" : ""}</td><td><button data-act="plan-remove" data-index="${index}" ${busy("plan")}>${icon("trash-2")}Remove</button></td></tr>`)) : ""}
      <form class="panel" data-form="plan"><div class="days">${DAYS.map((name, day) => html`<label class="day"><input type="checkbox" name="day" value="${day}">${name.slice(0, 3)}</label>`)}</div>
      <div class="line"><div class="field"><label for="p-start">Start at</label><input id="p-start" type="time" required value="09:00"></div><div class="field"><label for="p-stop">Stop at</label><input id="p-stop" type="time" required value="18:00"></div><button class="go" ${busy("plan")}>${icon("plus")}Add</button></div></form>
      <label class="check"><input type="checkbox" data-power="sign-in" ${S.signIn ? new Markup("checked") : ""}>Open Green Server in the background when I sign in to Windows</label></section>`;
  const LEVELS = [5, 10, 15, 20, 30, 50];
  const powerCard = () => (S.power ? html`<section class="block" data-key="power"><h2>Power</h2><p class="lead">For this computer and all its servers.</p>
      <label class="check"><input type="checkbox" data-power="awake" ${S.power.keep_awake ? new Markup("checked") : ""}>Keep this computer awake while a server is on</label>
      <p class="soft">Only while it is plugged in. Closing the lid or choosing Sleep still puts it to sleep.${S.power.awake_now ? " It is being kept awake now." : ""}</p>
      <div class="field"><label for="stop-at">When the battery is low</label><select id="stop-at" data-power="level"><option value="" ${S.power.stop_at_percent ? "" : new Markup("selected")}>Do nothing</option>${LEVELS.map((level) => html`<option value="${level}" ${S.power.stop_at_percent === level ? new Markup("selected") : ""}>Shut the servers down at ${level}%</option>`)}</select></div></section>` : "");
  // Shown on every page, because the servers are about to stop.
  function lowBattery() {
    const { on_mains, battery_percent: left, stop_at_percent: stop } = S.power ?? {};
    if (on_mains !== false || left == null || left > (stop ?? 0) + 10 || !awake().length) return "";
    return html`<div class="airwaves" data-key="battery">${note("bad", "triangle-alert", html`<strong>Battery at ${left}%</strong><p>${stop ? `Public links close and your servers shut down at ${stop}%.` : "Your servers stop without saving when it is empty."} Plug this computer in.</p>`)}</div>`;
  }

  function settings(one) {
    const off = one.state === "stopped", now = S.draft ?? one;
    const changed = ["vcpus", "memory_mib", "disk_gib"].some((key) => now[key] !== one[key]);
    return html`<section class="page" data-key="settings">${intro("settings", "Settings", "Change how much of this computer the server may use, or remove it.")}
      ${off || one.state === "failed" ? "" : note("", "info", html`<strong>Stop the server to change these</strong><p>Nothing on its disk is lost.</p>${one.state === "running" ? html`<button data-act="power" data-action="stop" ${busy("power")}>${icon("square")}Stop server</button>` : ""}`)}
      <section class="block"><h2>Size</h2><p class="lead">The disk can grow but never shrink.</p>
      ${off ? html`<div class="panel">${sizeFields(now, one.disk_gib)}<div class="row"><button class="go" data-act="resize" ${changed ? busy("resize") : new Markup("disabled")}>${icon("check")}Save size</button>${changed ? html`<button data-act="size-undo">${icon("undo-2")}Undo</button>` : ""}</div></div>` : facts([["cpu", "Processor", threads(one.vcpus)], ["memory-stick", "Memory", mib(one.memory_mib)], ["hard-drive", "Disk", `${one.disk_gib} GB`]])}</section>
      <section class="block"><h2>Web access: ${one.internet ? "on" : "off"}</h2><p class="lead">${INTERNET}</p><div><button data-act="internet" data-on="${!one.internet}" ${off ? busy("internet") : new Markup("disabled")}>${icon("globe")}Turn web access ${one.internet ? "off" : "on"}</button></div></section>
      ${planner(one)}${powerCard()}
      ${accounts(one).length ? html`<section class="block" data-key="accounts"><h2>Connected accounts</h2>${accounts(one).map(accountCard)}</section>` : ""}
      <section class="block"><h2>Delete this server</h2><p class="lead">This erases its disk and everything on it: apps, databases and files. It can’t be undone.</p>
      ${accounts(one).length ? html`<p>Sign out of the connected accounts above first. Otherwise this server stays listed in them.</p>` : off || one.state === "failed" ? html`<form class="line" data-form="delete"><div class="field"><label for="d-name">Type ${one.name} to confirm</label><input id="d-name" required spellcheck="false" autocomplete="off"></div><button class="danger" ${busy("delete")}>${icon("trash-2")}Delete server</button></form>` : ""}</section>${support()}</section>`;
  }

  // Always drawn, on every tab, so nobody forgets that something is public.
  const airName = (port) => S.names[port] ?? `Port ${port}`;
  // What each company gives, in the user's words. The company's own name comes second.
  const GIVES = { cloudflare: "Temporary link", tailscale: "Free permanent address", "cloudflare-domain": "My own domain" };
  const risks = ({ id, name: company, own_address: own }) => [own ? ["link", "The address is yours", "It stays the same. It works while this computer is awake and Green Server is open."] : id === "tailscale" ? ["link", "The address stays the same", "It works while this computer is awake and Green Server is open. Each server can share one app this way."] : ["clock", "The link is temporary", "You get a new address each time. It works while this computer is awake and Green Server is open."], ["globe", `It travels through ${company}`, `${company} is a company outside your home. It makes the link and can read what passes through it.`], ["triangle-alert", "Only share what you can lose", "If someone breaks into your app, everything in this server is at risk. Windows files are not in it, except copies you sent."]];
  // "Your own domain (Cloudflare)" names the choice. The texts need the company behind it.
  const readProviders = async () => (await invoke("providers")).map((one) => ({ ...one, name: one.name.match(/\((.+)\)$/)?.[1] ?? one.name }));
  const provider = () => S.sharing.providers.find((one) => one.id === S.sharing.provider);
  const choice = (field, value, picture, title, text) => html`<label class="pick"><input type="radio" name="${field}" data-choice="${field}" value="${value}" ${S.sharing[field] === value ? new Markup("checked") : ""}>${icon(picture)}<span><strong>${title}</strong>${text}</span></label>`;
  const LATER = [["gamepad-2", "Games", "Links for games, through playit.gg."]];
  function askLive() {
    const { sharing } = S, chosen = provider(), { account } = sharing, connect = chosen?.own_address && !account?.connected;
    return html`<form class="ask" data-key="ask" data-form="live" tabindex="-1" aria-labelledby="ask-title">${badge("radio-tower")}<div><div><h2 id="ask-title">Put ${sharing.name} on the internet?</h2><p class="soft">Choose the kind of link. You can choose differently for each app. To change it later, stop sharing and go live again. The address changes too.</p></div>
      <div class="picks">${sharing.providers.map((one) => choice("provider", one.id, one.own_address ? "globe" : one.needs_account ? "key-round" : "zap", GIVES[one.id] ?? one.name, `By ${one.name}. ${one.own_address ? "For a web address you already own and use with Cloudflare. Needs an account." : one.needs_account ? "Needs an account. Your browser opens so you can sign in or make one." : "No account needed, so it is the easiest to start with."} ${one.cost ? one.cost.replace(/\.?$/, ".") : ""}`))}
        ${LATER.map(([picture, title, text]) => html`<div class="pick later">${icon(picture)}<span><strong>${title}</strong>${text} Coming later.</span></div>`)}</div>
      ${chosen ? html`<h3>Who may open it?</h3>
      <div class="picks">${chosen.invitations ? choice("who", "invited", "users", "Only people I invite", "They type their email and get a code. They need no account.") : ""}${choice("who", "anyone", "globe", chosen.own_address ? "Anyone with the address" : "Anyone with the link", "There is no password, unless your app has one.")}</div>
      ${chosen.warning ? note("", "triangle-alert", html`<strong>Before you connect ${chosen.name}</strong><p>${chosen.warning}</p>`) : ""}
      ${sharing.who === "invited" ? html`<div class="field"><label for="mails">Emails of the people you invite</label><textarea id="mails" rows="2" required spellcheck="false" placeholder="friend@example.com"></textarea><span class="soft">Separate them with spaces or new lines. For everyone at a company or school, write *@example.com</span></div>` : ""}
      ${chosen.own_address && !connect ? html`<div class="field"><label for="address">Address for this app</label><input id="address" required placeholder="shop.example.com" spellcheck="false" autocomplete="off"><span class="soft">Use the domain you connected, with any word in front. Green Server creates the address for you. It never replaces an address that is already in use, so your existing website stays as it is.</span></div>
        <div class="row"><span class="state"><i class="dot good"></i>${chosen.name} is connected</span>${risky("disconnect", "Disconnect", "Really disconnect", "disconnect", { provider: chosen.id }, "x")}</div>
        ${sharing.made?.length ? html`<div class="field"><strong>Addresses Green Server made</strong><span class="soft">They stay in your ${chosen.name} account after you stop sharing, so you can use them again. Remove the ones you no longer need before you disconnect, because Green Server can’t remove them afterwards.</span>${sharing.made.map((address) => { const live = S.live.some((one) => one.url === `https://${address}`); return html`<div class="row" data-key="made-${address}"><code>${address}</code>${live ? html`<span class="soft">Live now. Stop sharing it first.</span>` : risky(`made-${address}`, "Remove", "Remove for good", "address-remove", { address })}</div>`; })}</div>` : ""}` : ""}
      ${connect ? note("", "key-round", html`<strong>${account?.visit ? "Finish in your browser" : `Connect ${chosen.name} first`}</strong><p>${account?.visit ? "Sign in, choose your domain and allow access. This page continues by itself." : "Your browser opens on their page. Sign in there and choose your domain. Green Server never sees your password. It keeps a key for that one domain, encrypted on this computer, until you disconnect."}</p>${account?.error ? html`<p>${account.error.message}</p>` : ""}`) : ""}
      <ul>${risks(chosen).map(([picture, title, text]) => html`<li>${icon(picture)}<div><strong>${title}</strong><span>${text}</span></div></li>`)}</ul>
      ${sharing.accepted ? "" : html`<div><label class="check"><input type="checkbox" id="terms-ok" data-key="terms-${chosen.id}" required>I accept ${chosen.name}’s terms and privacy policy</label><div class="row">${[["terms", "Read the terms"], ["privacy", "Read the privacy policy"]].map(([page, label]) => html`<button type="button" class="text" data-act="page" data-provider="${chosen.id}" data-page="${page}">${icon("external-link")}${label}</button>`)}</div></div>`}` : ""}
      <div class="row"><button class="go" ${chosen ? busy("go-live") : new Markup("disabled")}>${connect ? html`${icon("external-link")}${account?.visit ? "Open the page again" : `Connect ${chosen.name}`}` : html`${icon("radio-tower")}Go live`}</button><button type="button" data-act="share-cancel">Not now</button></div></div></form>`;
  }
  const airwaves = () => html`<div class="airwaves">${S.live.map((one) => { const name = airName(one.guest_port), key = `air-${one.guest_port}`; return html`<div class="air ${one.state}" data-key="${key}">${icon("radio-tower")}<div>${one.state === "live" ? html`<strong>${name} is live on the internet</strong><code>${one.url}</code><span>${one.allowed_mail.length ? `Invited: ${one.allowed_mail.join(", ")}` : "Anyone with the link can open it."}</span>` : one.state === "starting" ? html`<strong>Putting ${name} on the internet</strong><span>${one.visit ? "Open the page to sign in or give permission, then come back. This continues by itself." : "Making the link. This can take a few minutes."}</span>` : html`<strong>${name} is not on the internet</strong><span>${one.error?.message}</span>${one.error?.detail ? html`<pre class="detail">${one.error.detail}</pre>` : ""}`}</div>
      <div class="row">${one.state === "live" ? html`<button data-act="copy" data-text="${one.url}">${icon("copy")}Copy link</button><button data-act="visit-live" data-port="${one.guest_port}">${icon("external-link")}Open</button>` : one.state === "starting" && one.visit ? html`<button data-act="visit-live" data-port="${one.guest_port}">${icon("external-link")}Open this page to continue</button><button data-act="copy" data-text="${one.visit}">${icon("copy")}Copy its address</button>` : ""}<button data-act="offline" data-port="${one.guest_port}" ${busy(key)}>${icon(one.state === "failed" ? "x" : "square")}${one.state === "failed" ? "Close" : "Stop sharing"}</button></div></div>`; })}${S.sharing ? askLive() : ""}</div>`;

  const VIEWS = { overview, terminal, containers, kubernetes, files, network, backups, logs, settings };
  function render() {
    drawRail();
    const one = server();
    if (S.fatal) draw(page, html`<section class="page" data-key="fatal"><h1>The engine isn’t answering</h1>${trouble(S.fatal)}<div><button class="go" data-act="recheck">${icon("refresh-cw")}Try again</button></div></section>`);
    else if (!S.host || !S.servers) draw(page, html`<section class="page" data-key="wait"><h1>Checking this computer</h1>${progress(null, "This takes a few seconds")}</section>`);
    else if (!one) draw(page, setupPage());
    else draw(page, html`${serverTop(one)}${lowBattery()}${airwaves()}${VIEWS[S.tab](one)}`);
    // Widths move through the style object, so the bars glide between values.
    for (const bar of page.querySelectorAll("[data-width]")) bar.style.width = bar.dataset.width === "" ? "" : `${bar.dataset.width}%`;
    if (S.tab === "terminal" && one) mountShells();
  }

  /* Terminals */
  const shells = new Map();
  let shown = null, nextShell = 1, observer;
  function mountShells() {
    const holder = document.getElementById("terms");
    if (!holder) return;
    for (const [key, one] of shells) {
      if (one.element.parentNode !== holder) holder.append(one.element);
      one.element.hidden = key !== shown;
    }
    const current = shells.get(shown);
    if (current && !current.term.element) { current.term.open(current.element); current.term.focus(); }
    if (observer?.holder !== holder) {
      observer?.disconnect();
      observer = new ResizeObserver(() => shells.get(shown)?.fit.fit());
      observer.holder = holder;
      observer.observe(holder);
    }
    current?.fit.fit();
  }
  async function openShell() {
    const key = nextShell++, id = S.id;
    S.shellTrouble = null;
    const term = new Terminal({ fontFamily: '"Geist Mono",Consolas,monospace', fontSize: 14, cursorBlink: true, scrollback: 5000, theme: { background: matchMedia("(prefers-color-scheme: dark)").matches ? "#080d0b" : "#101c17", foreground: "#e8f1ec", cursor: "#ffd24a", selectionBackground: "#2c5a45" } });
    const fit = new FitAddon.FitAddon();
    term.loadAddon(fit);
    const one = { term, fit, element: document.createElement("div"), ended: false, id };
    shells.set(key, one);
    shown = key;
    await document.fonts.load('14px "Geist Mono"');
    render();
    const channel = new Channel();
    channel.onmessage = (bytes) => {
      if (bytes.length) term.write(new Uint8Array(bytes));
      else { one.ended = true; term.write("\r\n[This shell has ended]\r\n"); render(); }
    };
    // One message at a time, so fast typing stays in order. The line starts with opening the shell,
    // because Windows asks the terminal a question at once and waits for its reply.
    const opened = invoke("shell_open", { id, shell: key, cols: term.cols, rows: term.rows, output: channel });
    let queue = opened.catch(() => {});
    const send = (command, extra) => { queue = queue.then(() => (one.ended ? null : invoke(command, { shell: key, ...extra }))).catch((error) => { if (!one.ended) complain(error); }); };
    term.onData((text) => send("shell_write", { text }));
    // As in Windows Terminal: Ctrl+V pastes, and Ctrl+C copies when text is selected. Otherwise Ctrl+C goes to the server.
    term.attachCustomKeyEventHandler((event) => {
      const key = event.key.toLowerCase();
      if (!event.ctrlKey || event.altKey || event.metaKey) return true;
      // The page pastes by itself when the terminal leaves the key alone.
      if (key === "v") return false;
      if (key !== "c" || !term.hasSelection()) return true;
      if (event.type === "keydown") {
        event.preventDefault();
        ACTIONS.copy({ text: term.getSelection() });
        term.clearSelection();
      }
      return false;
    });
    term.onResize(({ cols, rows }) => send("shell_resize", { cols, rows }));
    try {
      await opened;
      one.open = true;
    } catch (error) {
      // Shown on the page, and not tried again until the user asks.
      S.shellTrouble = problem(error);
      closeShell(key);
      S.closedAll = !shells.size;
      render();
    }
  }
  function closeShell(key) {
    const one = shells.get(key);
    if (!one) return;
    one.ended = true;
    if (one.open) invoke("shell_close", { shell: key }).catch(complain);
    one.term.dispose();
    one.element.remove();
    shells.delete(key);
    if (shown === key) shown = [...shells.keys()].at(-1) ?? null;
  }

  /* Reading the engine */
  // Programs colour their messages with codes, which mean nothing outside a terminal.
  const readable = (text) => text.replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b\[[0-9;?]*[A-Za-z]|\x1b[()][A-Z0-9]|[\x00-\x08\x0b-\x1f]/g, "");
  const runtimes = () => ["docker", "podman"].filter(installed);
  async function readBoxes(names) {
    const id = S.id;
    const all = await Promise.all(names.map(async (runtime) => (await invoke("containers", { id, runtime })).map((box) => ({ ...box, runtime }))));
    return all.flat();
  }
  // Each reads one screen and returns what changed. Nothing is stored until `load` knows the answer is still wanted.
  const LOADERS = {
    async overview(id) {
      // Apps shows this list at once, so it needs to know whose apps these are.
      const names = runtimes(), runtime = names.includes(S.runtime) ? S.runtime : names[0];
      const boxes = await readBoxes(names), stats = await invoke("stats", { id });
      return { runtime, boxes, listed: true, stats, samples: [...S.samples, stats].slice(-60) };
    },
    async containers(id) {
      const names = runtimes(), runtime = names.includes(S.runtime) ? S.runtime : names[0];
      if (!runtime) return { runtime };
      const [boxes, pictures, ports] = await Promise.all([readBoxes(names), invoke("container_images", { id, runtime }), invoke("ports", { id })]);
      return { runtime, boxes, listed: true, pictures, ports };
    },
    kubernetes: async (id) => (installed("k3s") ? { cluster: await invoke("cluster", { id }) } : null),
    files: async (id) => (S.doc ? null : { listing: await invoke("list_files", { id, path: S.listing?.path ?? null }) }),
    network: async (id) => ({ ports: await invoke("ports", { id }) }),
    async terminal() { if (!shells.size && !S.closedAll) await openShell(); },
  };
  let pass = 0;
  // One pass at a time. A pass that finishes after the user moved on is thrown away by `pass`.
  async function load() {
    const mine = ++pass, stale = () => mine !== pass;
    try {
      const [images, servers] = await Promise.all([server() && S.images.length ? S.images : invoke("images"), invoke("servers"), S.host ?? invoke("host").then((host) => { S.host = host; })]);
      // The engine's own program is fetched once. When that ends, the computer check changes.
      if (S.host && !S.host.backend) {
        const before = S.setup?.active;
        S.setup = await invoke("backend_setup");
        if (!S.setup.active && !S.setup.error && (before || S.asked)) { S.host = await invoke("host"); S.asked = false; }
      }
      if (stale()) return;
      if (S.servers === null || (S.id && !servers.some((one) => one.id === S.id))) select(servers[0]?.id ?? null);
      Object.assign(S, { images, servers, fatal: null });
      if (!S.providers.length && servers.some((one) => one.accounts?.length)) S.providers = await readProviders();
      // Steps that wait for a server to be asleep: a new size, a backup, a start.
      if (S.leaving === "stopping") {
        if (!busyServers().length) { invoke("leave", { hide: false }); return; }
        drawLeave();
      }
      const { next } = S, target = next && servers.find((one) => one.id === next.id);
      if (next && (!target || target.state === "failed")) S.next = null;
      else if (target?.state === "stopped" && !S.busy.has("next")) {
        // The server must come back even when its backup failed, so its error is said here.
        if (next.saved && target.error) complain(target.error);
        else if (next.saved) say("Backup finished and checked.");
        const [command, extra] = next.steps.shift() ?? [];
        next.saved = command === "back_up";
        if (!next.steps.length && !next.saved) S.next = null;
        if (command) work("next", () => invoke(command, { id: next.id, ...extra }));
      }
      if (!running()) {
        for (const key of [...shells.keys()]) closeShell(key);
        Object.assign(S, { parts: null, boxes: [], listed: false, pictures: [], cluster: null, samples: [], stats: null, closedAll: false, live: [], sharing: null });
      }
    } catch (error) {
      if (!stale()) { S.fatal = problem(error); render(); }
      return;
    }
    // Free disk space changes, and nobody should wait for that answer.
    if (pass % 20 === 0) invoke("host").then((host) => { S.host = host; }, () => {});
    const { id, tab } = S;
    try {
      const saved = await invoke("backups"), place = S.place ?? await invoke("backup_place");
      if (stale()) return;
      const power = await invoke("power"), copied = server()?.state === "copying" ? await invoke("backup_progress", { id }) : null;
      const sizes = id && tab === "overview" ? await invoke("sizes", { id }) : S.sizes;
      if (stale()) return;
      Object.assign(S, { backups: saved, place, power, copied, sizes });
      if (id && tab === "settings") {
        const [plan, signIn] = await Promise.all([invoke("schedule", { id }), invoke("opens_at_sign_in")]);
        if (stale()) return;
        Object.assign(S, { plan, signIn });
      }
      if (id && tab === "logs") {
        if (S.form?.engine) {
          const lines = await invoke("server_log", { id, after: S.log.at(-1)?.seq ?? 0 });
          if (stale()) return;
          S.log = [...S.log, ...lines].slice(-2000);
        } else {
          const text = await invoke("console", { id });
          if (stale()) return;
          S.screen = readable(text.slice(-200000));
        }
      }
      if (id && running()) {
        if (!S.parts || S.parts.some((part) => part.installing) || pass % 15 === 0) {
          // Files and the terminal work without this answer, so a failure here stops nothing else.
          const answer = await invoke("components", { id }).then((parts) => ({ parts, partsTrouble: null }), (error) => ({ partsTrouble: problem(error) }));
          if (stale()) return;
          Object.assign(S, answer);
        }
        // An engine without this part just has nothing public.
        const live = await invoke("live", { id }).catch(() => []);
        if (stale()) return;
        S.live = live;
        // The user may be signing in on the provider's page right now.
        if (S.sharing?.account && !S.sharing.account.connected) {
          const { sharing } = S, account = await invoke("account", { provider: sharing.provider });
          if (sharing.account) sharing.account = account;
          if (account.connected) sharing.made = await invoke("addresses", { provider: sharing.provider });
          if (stale()) return;
        }
        const answer = await LOADERS[tab]?.(id);
        if (stale()) return;
        Object.assign(S, answer);
        for (const box of S.boxes) for (const port of doors(box)) S.names[port.guest_port] = box.name;
      }
      if (stale()) return;
      S.trouble = null;
    } catch (error) {
      if (stale()) return;
      S.trouble = problem(error);
    }
    const log = document.getElementById("log"), bottom = log && log.scrollHeight - log.scrollTop - log.clientHeight < 40;
    render();
    if (tab === "logs" && (bottom || !log)) newest();
  }
  // Logs open at their newest lines.
  const newest = () => document.getElementById("log")?.scrollTo(0, 1e9);
  const quick = () => S.servers?.some((one) => !["running", "stopped", "failed"].includes(one.state)) || S.images.some((image) => image.downloading) || S.setup?.active;
  // The window asks before it closes, because some things need this program.
  const busyServers = () => (S.servers ?? []).filter((one) => !["stopped", "failed"].includes(one.state));
  const leave = document.getElementById("leave");
  function drawLeave() {
    const names = busyServers().map((one) => one.name).join(", ");
    draw(leave, S.leaving === "stopping"
      ? html`<h2>Stopping your servers</h2>${progress(null, `Waiting for ${names || "the last step"}. Green Server closes by itself afterwards`)}<div class="row"><button data-act="leave-no">${icon("x")}Keep it open</button></div>`
      : html`<h2>Close Green Server?</h2><p>${names} ${busyServers().length === 1 ? "is" : "are"} still on. Web access, games and public links only work while Green Server is open.${busyServers().some((one) => ["copying", "creating"].includes(one.state)) ? " One of them is being created or backed up, and closing now loses that work." : ""}</p>
        <div class="grid"><button class="go" data-act="leave-hide">${icon("house")}Keep hosting in the background</button><button data-act="leave-stop">${icon("power")}Stop the servers, then close</button><button data-act="leave-quit">${icon("x")}Close, and leave the servers on</button><button class="text" data-act="leave-no">Cancel</button></div><p class="soft">In the background, find it again next to the clock.</p>`);
  }
  // Each channel carries one question, so a page that stopped working can’t keep the window open.
  function listen() {
    const ask = new Channel();
    ask.onmessage = question;
    invoke("on_close", { ask });
  }
  async function question() {
    listen();
    S.servers = await invoke("servers").catch(() => S.servers);
    if (!busyServers().length) { invoke("leave", { hide: false }); return; }
    if (S.leaving !== "stopping") S.leaving = "asking";
    drawLeave();
    if (!leave.open) leave.showModal();
  }
  // Escape answers "Cancel".
  leave.addEventListener("close", () => { S.leaving = null; });
  listen();
  invoke("support_pages").then((pages) => { S.support = pages; });

  /* About */
  const about = document.getElementById("about");
  // The policy is a plain text file: headings, lists and paragraphs.
  const policy = (text) => (text ?? "").trim().split(/\r?\n\s*\r?\n/).map((part) => {
    const lines = part.split(/\r?\n/);
    if (/^#+ /.test(part)) return html`<h3>${lines[0].replace(/^#+ /, "")}</h3>${lines.length > 1 ? policy(lines.slice(1).join("\n")) : ""}`;
    const first = lines.findIndex((line) => line.startsWith("- "));
    if (first < 0) return html`<p>${part}</p>`;
    const items = lines.slice(first).join("\n").slice(2).split("\n- ");
    return html`${first ? html`<p>${lines.slice(0, first).join(" ")}</p>` : ""}<ul>${items.map((item) => html`<li>${item}</li>`)}</ul>`;
  });
  function showAbout(part) {
    draw(about, html`<div class="row between"><h2 id="about-title">About Green Server</h2><button class="text" data-act="about-close" aria-label="Close">${icon("x")}</button></div>
      <p>Green Server turns this computer into a server of your own. Version ${S.support.version}.</p>
      <div class="row">${supportButtons()}</div>
      <details><summary>Privacy policy</summary><div class="policy">${policy(S.support.privacy)}</div></details>`);
    const details = about.querySelector("details");
    details.open = part === "privacy";
    about.showModal();
    about.scrollTop = 0;
    if (details.open) details.querySelector("summary").focus();
  }

  let timer;
  async function loop() {
    clearTimeout(timer);
    // Steps that were asked for go on while the window is minimized or hidden.
    if (!document.hidden || S.next || S.leaving) await load();
    clearTimeout(timer);
    timer = setTimeout(loop, quick() && !running() ? 1000 : S.tab === "kubernetes" ? 4000 : 2500);
  }
  function select(id) {
    if (id === S.id) return;
    for (const key of [...shells.keys()]) closeShell(key);
    Object.assign(S, { id, tab: "overview", shellTrouble: null, parts: null, partsTrouble: null, partsTrouble: null, runtime: null, boxes: [], listed: false, pictures: [], cluster: null, ports: [], log: [], screen: "", samples: [], stats: null, trouble: null, form: null, output: null, listing: null, doc: null, going: null, project: null, draft: null, closedAll: false, live: [], names: {}, sharing: null });
  }

  // Runs one request, blocks its own button meanwhile, then shows the engine's new answer.
  async function work(key, action, done) {
    if (S.busy.has(key)) return;
    S.busy.add(key);
    S.sure = null;
    // A new try answers the last error.
    if (toast.className === "bad") toast.hidden = true;
    render();
    try {
      const result = await action();
      await done?.(result);
    } catch (error) {
      // Later steps make no sense once one of them failed.
      if (key === "next") S.next = null;
      complain(error);
    } finally {
      S.busy.delete(key);
      loop();
    }
  }
  const value = (id) => document.getElementById(id).value.trim();
  const lines = (id) => value(id).split("\n").map((line) => line.trim()).filter(Boolean);
  const leaveDoc = () => {
    if (S.doc && document.getElementById("text")?.value !== S.doc.text && !S.doc.warned) {
      S.doc.warned = true;
      say("You have unsaved changes. Press again to drop them.");
      return false;
    }
    S.doc = null;
    return true;
  };
  const showOutput = (title, again) => work("output", again, (text) => { S.output = { title, text: readable(text), again }; render(); document.getElementById("output")?.scrollTo(0, 1e9); });

  const START = ["server_action", { action: "start" }];
  async function whenAsleep(steps) {
    const { id, state } = server();
    S.next = { id, steps };
    try { if (state === "running") await invoke("server_action", { id, action: "stop" }); } catch (error) { S.next = null; throw error; }
  }
  function switchMode(mode) {
    const { id, state } = server(), size = sizeOf(mode);
    S.asking = null;
    return work("mode", async () => {
      if (!size) { for (const one of awake()) await invoke("server_action", { id: one.id, action: "stop" }); return; }
      await invoke("change_size", { id, vcpus: size.vcpus, memoryMib: size.memory_mib });
      if (state === "stopped") await invoke("server_action", { id, action: "start" });
    });
  }
  let hop = 0;
  const ACTIONS = {
    dismiss() { toast.hidden = true; },
    sure(data) { if (S.sure === data.sure) ACTIONS[data.then](data); else { S.sure = data.sure; render(); } },
    select({ id }) { if (!leaveDoc()) return; select(id || null); render(); loop(); },
    tab({ tab }) {
      if (!leaveDoc()) return;
      Object.assign(S, { tab, asking: null, restoring: null, form: null, output: null, project: null, draft: null, trouble: null, sure: null });
      render();
      page.scrollTop = 0;
      newest();
      loop();
    },
    recheck: () => work("recheck", async () => { S.host = null; S.host = await invoke("host"); }),
    "engine-get": () => work("engine-get", () => { S.asked = true; return invoke("setup_backend"); }),
    "engine-stop": () => work("engine-stop", () => { S.asked = false; return invoke("cancel_backend_setup"); }),
    internet: ({ on }) => work("internet", () => invoke("set_internet", { id: S.id, internet: on === "true" })),
    example: ({ index }) => work("example", async () => {
      const { secret, slow, ...preset } = PRESETS[index][2];
      S.form = { ...S.form, slow };
      // A fresh random password, so no example ever runs with a known one.
      const password = secret && Array.from(crypto.getRandomValues(new Uint8Array(18)), (byte) => byte.toString(16).padStart(2, "0")).join("");
      fillRun({ ...await withFreePort(preset), env: secret && `${secret}=${password}` });
    }),
    "run-folder": () => work("run-folder", async () => {
      const { listing } = S;
      const manifest = has(listing, "package.json") ? JSON.parse(await invoke("read_file", { id: S.id, path: join(listing.path, "package.json") })) : null;
      const filled = recipe(listing, manifest);
      if (!filled) { say("This project doesn’t say how it starts.", "Add a \"start\" script to package.json, or name the main file server.js or index.js.", true); return; }
      ACTIONS.tab({ tab: "containers" });
      if (!runtimes().length) { say("Install Docker or Podman first, then run the project from Files."); return; }
      S.runtime ??= runtimes()[0];
      S.form = { run: true, project: kindOf(listing), slow: kindOf(listing) !== "website" };
      const ready = await withFreePort(filled);
      render();
      fillRun(ready);
    }),
    share: ({ port, name }) => work(`share-${port}`, async () => {
      const providers = await readProviders();
      S.sharing = { port: Number(port), name, providers };
      render();
      page.scrollTop = 0;
      page.querySelector(".ask").focus();
    }),
    "address-remove": ({ address }) => work(`made-${address}`, () => invoke("remove_address", { provider: S.sharing.provider, address }), async () => { await pickProvider(S.sharing.provider); say(`${address} is removed.`); }),
    disconnect: ({ provider }) => work("disconnect", async () => { await invoke("disconnect", { provider }); await pickProvider(provider); }),
    "share-cancel"() { S.sharing = null; render(); },
    page: ({ provider, page }) => work("page", () => invoke("open_page", { provider, page })),
    "sign-out": ({ provider }) => work(`account-${provider}`, () => invoke("sign_out", { id: S.id, provider }), () => say("Signed out.")),
    forget: ({ provider }) => work(`account-${provider}`, () => invoke("forget_account", { id: S.id, provider })),
    offline: ({ port }) => work(`air-${port}`, () => invoke("go_offline", { id: S.id, guestPort: Number(port) }), () => say("It is off the internet.", S.live.find((one) => one.guest_port === Number(port))?.provider === "cloudflare-domain" ? "Its name stays in your Cloudflare DNS, ready for next time. Until then visitors see an error page from Cloudflare. You can remove it in the Go live form." : null)),
    "visit-live": ({ port }) => work("visit-live", () => invoke("open_live", { id: S.id, guestPort: Number(port) })),
    visit: ({ port }) => work(`visit-${port}`, () => invoke("open_port", { hostPort: Number(port) })),
    download: ({ id }) => work("download", () => invoke("download_image", { id: id ?? imageId() })),
    "download-stop": ({ id }) => work("download-stop", () => invoke("cancel_download", { id: id ?? imageId() })),
    preset({ part }) { S.draft = { ...(S.draft ?? pick(server())), ...share(Number(part)) }; syncSliders(); render(); },
    power: ({ action }) => work("power", () => invoke("server_action", { id: S.id, action })),
    install: ({ name }) => work(`install-${name}`, async () => { await invoke("install_component", { id: S.id, name }); S.parts = null; }),
    async copy({ text }) { try { await navigator.clipboard.writeText(text); say("Copied."); } catch { say("Copying failed.", text, true); } },
    shell({ shell }) { shown = Number(shell); render(); shells.get(shown).term.focus(); },
    "shell-new": () => openShell(),
    "shell-close"() { closeShell(shown); S.closedAll = !shells.size; render(); },
    runtime({ name }) { Object.assign(S, { runtime: name, pictures: [], output: null }); loop(); },
    "log-kind"({ engine }) { S.form = { engine }; S.trouble = null; render(); newest(); loop(); },
    "run-form"() { S.form = { ...S.form, run: !S.form?.run }; render(); document.getElementById("c-image")?.focus(); },
    box({ name, action }) {
      const { id, runtime } = S, box = S.boxes.find((one) => one.id === name), left = S.boxes.filter((one) => one !== box);
      // Ports that only this app used would lead nowhere, so they close with it.
      const unused = action === "remove" && box ? doors(box).filter((port) => !left.some((one) => doors(one).includes(port))) : [];
      work(`box-${name}`, async () => {
        await invoke("container_action", { id, runtime, name, action });
        for (const { guest_port: guestPort, host_port: hostPort, protocol } of unused) {
          if (protocol === "tcp" && S.live.some((one) => one.guest_port === guestPort)) await invoke("go_offline", { id, guestPort });
          await invoke("unpublish", { id, hostPort, protocol });
        }
      }, () => { if (action === "remove") S.output = null; });
    },
    "box-logs"({ name, title }) { const { id, runtime } = S; showOutput(`Logs of ${title}`, () => invoke("container_logs", { id, runtime, name })); },
    "pod-logs"({ namespace, name }) { const { id } = S; showOutput(`Logs of ${name}`, () => invoke("pod_logs", { id, namespace, name })); },
    "output-again"() { showOutput(S.output.title, S.output.again); },
    "output-close"() { S.output = null; render(); },
    "apply-form"() { S.form = { ...S.form, apply: !S.form?.apply }; render(); document.getElementById("yaml")?.focus(); },
    scale: ({ kind, namespace, name, replicas }) => work(`${kind}/${namespace}/${name}`, () => invoke("kube_action", { id: S.id, kind, namespace, name, action: { do: "scale", replicas: Number(replicas) } })),
    rollout: ({ kind, namespace, name }) => work(`${kind}/${namespace}/${name}`, () => invoke("kube_action", { id: S.id, kind, namespace, name, action: { do: "restart" } }), () => say(`Restarting ${name}.`)),
    "kube-delete": ({ kind, namespace, name }) => work(`${kind}/${namespace}/${name}`, () => invoke("kube_action", { id: S.id, kind, namespace, name, action: { do: "delete" } })),
    // The last folder pressed wins, so a press while another folder is loading still counts.
    folder({ path }) {
      const mine = ++hop;
      S.going = path;
      return work(`folder-${mine}`, () => invoke("list_files", { id: S.id, path }), (listing) => {
        if (mine !== hop) return;
        S.listing = listing;
        page.scrollTop = 0;
      }).finally(() => { if (mine === hop) { S.going = null; render(); } });
    },
    open: ({ path }) => work("open", () => invoke("read_file", { id: S.id, path }), (text) => {
      // Text boxes turn Windows line endings into plain ones, so remember which kind to save.
      const windows = text.includes("\r\n");
      S.doc = { path, saved: text, text: text.replaceAll("\r\n", "\n"), windows };
    }),
    "doc-close"() { if (leaveDoc()) loop(); },
    "doc-save"() {
      const doc = S.doc, text = document.getElementById("text").value, after = doc.windows ? text.replaceAll("\n", "\r\n") : text;
      work("save", () => invoke("save_file", { id: S.id, path: doc.path, before: doc.saved, after }), () => { Object.assign(doc, { saved: after, text, warned: false }); say("Saved."); });
    },
    remove: ({ path }) => work(`file-${path}`, () => invoke("remove_entry", { id: S.id, path })),
    choose: () => work("choose", () => invoke("choose_project"), (project) => { S.project = project; }),
    "project-close"() { S.project = null; render(); },
    unpublish: ({ port, protocol }) => work(`port-${protocol}-${port}`, () => invoke("unpublish", { id: S.id, hostPort: Number(port), protocol })),
    mode({ mode }) {
      const one = server();
      S.asking = null;
      if (mode === modeOf(one)) say(`${MODES.find(([key]) => key === mode)[2]} is already on.`);
      else if (mode === "personal" ? awake().length : one.state === "running") S.asking = mode;
      else switchMode(mode);
      render();
    },
    "mode-no"() { S.asking = null; render(); },
    "mode-go"() { switchMode(S.asking); },
    backup: () => work("backup", () => whenAsleep([["back_up"], ...(running() ? [START] : [])])),
    // Cancelling is an answer too, so the steps after it go on without calling it a success.
    "backup-stop": () => work("backup-stop", () => { if (S.next) S.next.saved = false; return invoke("cancel_backup", { id: S.id }); }, () => say("Backup cancelled.")),
    "backup-delete": ({ id }) => work(`backup-${id}`, () => invoke("delete_backup", { backup: id }), () => say("Backup deleted.")),
    "backup-place": () => work("backup-place", () => invoke("choose_backup_place"), (place) => { S.place = place; }),
    "backup-usual": () => work("backup-place", () => invoke("usual_backup_place"), (place) => { S.place = place; }),
    "plan-remove": ({ index }) => savePlan(S.plan.filter((_, i) => i !== Number(index))),
    about: ({ page }) => showAbout(page),
    "about-close": () => about.close(),
    support: ({ page }) => work("support", () => invoke("open_support", { page })),
    "leave-no"() { leave.close(); },
    "leave-hide"() { leave.close(); invoke("leave", { hide: true }).catch(complain); },
    "leave-quit"() { invoke("leave", { hide: false }); },
    async "leave-stop"() {
      Object.assign(S, { leaving: "stopping", next: null });
      drawLeave();
      try {
        for (const one of awake()) await invoke("server_action", { id: one.id, action: "stop" });
      } catch (error) { leave.close(); complain(error); }
      loop();
    },
    restore({ id }) { S.restoring = id; render(); document.getElementById("r-name").select(); },
    "restore-no"() { S.restoring = null; render(); },
    resize: () => work("resize", () => invoke("resize_server", { id: S.id, size: S.draft }), () => { S.draft = null; say("Size saved. It applies when the server starts."); }),
    "size-undo"() { S.draft = pick(server()); syncSliders(); S.draft = null; render(); },
  };
  async function pickProvider(id) {
    const own = S.sharing.providers.find((one) => one.id === id).own_address;
    const [accepted, account] = await Promise.all([invoke("terms_accepted", { provider: id }), own ? invoke("account", { provider: id }) : null]);
    // A key is needed to remove an address, so without one there is nothing to offer.
    const made = account?.connected ? await invoke("addresses", { provider: id }) : [];
    Object.assign(S.sharing, { provider: id, accepted, account, made });
    S.sharing.who = provider().invitations ? "invited" : "anyone";
  }
  const imageId = () => (S.images.find((one) => one.id === S.form?.image) ?? S.images[0])?.id;
  const pick = ({ vcpus, memory_mib, disk_gib }) => ({ vcpus, memory_mib, disk_gib });
  const syncSliders = () => { for (const input of page.querySelectorAll("[data-size]")) input.value = S.draft[input.dataset.size]; };

  const savePlan = (slots) => work("plan", () => invoke("set_schedule", { id: S.id, slots }), () => { S.plan = slots; say(slots.length ? "Schedule saved." : "Schedule removed."); });
  const FORMS = {
    plan() {
      const days = [...page.querySelectorAll("[name=day]:checked")].map((box) => Number(box.value)), start = minutes(value("p-start")), stop = minutes(value("p-stop"));
      if (!days.length) { say("Choose at least one day.", null, true); return; }
      if (start === stop) { say("Choose two different times.", null, true); return; }
      const slots = [...S.plan, ...days.map((day) => ({ day, start, stop }))].sort((a, b) => a.day - b.day || a.start - b.start);
      savePlan(slots);
    },
    restore: () => work("restore", () => invoke("restore_backup", { backup: S.restoring, name: value("r-name") }), async (id) => { S.restoring = null; S.servers = await invoke("servers"); select(id); say("Making the new server. Start it when it is ready."); }),
    create: () => work("create", () => invoke("create_server", { spec: { name: value("name"), image: imageId(), internet: document.getElementById("internet").checked, ...S.draft } }), async (id) => { S.servers = await invoke("servers"); select(id); S.next = { id, steps: [START] }; loop(); }),
    run() {
      const pairs = value("c-ports").split(/[\s,]+/).filter(Boolean).map((pair) => { const [ports, protocol = "tcp"] = pair.toLowerCase().split("/"); return [...ports.split(":").map(Number), protocol]; });
      if (pairs.some((pair) => pair.length !== 3 || !["tcp", "udp"].includes(pair[2]) || pair.slice(0, 2).some((n) => !Number.isInteger(n) || n < 1 || n > 65535))) { say("Write ports as server:container, such as 8080:80.", null, true); return; }
      // Just after the page opens, the list that picks the tool may still be loading.
      const { id } = S, runtime = S.runtime ?? runtimes()[0], open = document.getElementById("c-open").checked;
      if (!runtime) { say("Still looking for Docker and Podman in the server. Press Run again in a moment.", null, true); return; }
      const fresh = { image: value("c-image"), name: value("c-name"), ports: pairs, env: lines("c-env"), volumes: lines("c-volumes"), command: words(value("c-command")), restart: document.getElementById("c-restart").checked };
      const { slow } = S.form;
      work("run", () => invoke("run_container", { id, runtime, new: fresh }), async () => {
        S.form = null;
        if (!open || !pairs.length) return;
        try {
          for (const [port, , protocol] of pairs) await invoke("publish", { id, guestPort: port, hostPort: port, protocol });
          say(slow ? "Started. The first start can take a few minutes while it installs its packages. Its address on this computer:" : pairs.every(([port, , protocol]) => forBrowser(port, protocol)) ? "Running. Open it on this computer at:" : "Running. Programs on this computer can reach it at:", pairs.map(([port, , protocol]) => addressOf(port, port, protocol)).join("\n"));
        } catch (error) { const { message, detail } = problem(error); say(`The container runs, but its port could not be opened. ${message}`, detail, true); }
      });
    },
    apply: () => work("apply", () => invoke("kube_apply", { id: S.id, manifest: document.getElementById("yaml").value }), (text) => { S.form = { ...S.form, apply: false }; say("Applied.", text); }),
    entry: (kind) => work("entry", () => invoke("create_entry", { id: S.id, parent: S.listing.path, name: value("e-name"), folder: kind === "folder" }), () => { document.getElementById("e-name").value = ""; }),
    import: () => work("import", () => invoke("import_project", { id: S.id, parent: S.listing.path, name: value("p-name") }), async (path) => { S.project = null; S.listing = await invoke("list_files", { id: S.id, path }); say("Copied to", path); }),
    live() {
      const { port, name, who, provider, accepted } = S.sharing, { id } = S;
      const mails = who === "invited" ? value("mails").split(/[\s,;]+/).filter(Boolean) : [];
      const bad = mails.find((mail) => !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(mail));
      // An empty list would open the link to everyone, so it is never sent by accident.
      if (who === "invited" && (!mails.length || bad)) { say(bad ? `${bad} isn’t an email address.` : "Write at least one email address.", null, true); return; }
      if (mails.length > 100) { say("You can invite up to 100 addresses.", null, true); return; }
      const own = S.sharing.providers.find((one) => one.id === provider).own_address, connecting = own && !S.sharing.account?.connected;
      if (connecting) {
        work("go-live", async () => {
          if (!accepted) await invoke("accept_terms", { provider });
          try { await invoke("connect", { provider }); } finally { if (S.sharing) await pickProvider(provider); }
        });
        return;
      }
      const address = own && value("address").toLowerCase();
      if (own && !/^([a-z0-9-]+\.)+[a-z]{2,}$/.test(address)) { say("Write an address such as shop.example.com, without https://.", null, true); return; }
      // The bare domain is where most people keep their main website.
      if (own && address.split(".").length === 2 && S.sharing.bare !== address) {
        S.sharing.bare = address;
        document.getElementById("address").value = `app.${address}`;
        say(`${address} may already be your main website, so app.${address} is filled in instead. You can change the word in front.`);
        return;
      }
      work("go-live", async () => {
        // The form can only be sent with the box ticked, so this is the user's own answer.
        if (!accepted) await invoke("accept_terms", { provider });
        if (own) await invoke("go_live_at", { id, guestPort: port, provider, address });
        else await invoke("go_live", { id, guestPort: port, provider, allowedMail: mails });
      }, () => { S.names[port] = name; S.sharing = null; });
    },
    publish: () => work("publish", () => { const guest = Number(value("guest")); return invoke("publish", { id: S.id, guestPort: guest, hostPort: Number(value("hostport")) || guest, protocol: value("protocol") }); }),
    delete() {
      if (value("d-name") !== server().name) { say("That isn’t this server’s name.", null, true); return; }
      work("delete", () => invoke("server_action", { id: S.id, action: "delete" }));
    },
  };

  document.addEventListener("click", (event) => {
    const button = event.target.closest("[data-act]");
    if (button) ACTIONS[button.dataset.act]({ ...button.dataset });
    else if (S.sure) { S.sure = null; render(); }
  });
  document.addEventListener("submit", (event) => {
    event.preventDefault();
    FORMS[event.target.dataset.form](event.submitter?.value);
  });
  document.addEventListener("change", ({ target }) => {
    const { power } = target.dataset;
    if (!power) return;
    const level = document.getElementById("stop-at").value;
    work("power-save", () => (power === "sign-in" ? invoke("set_opens_at_sign_in", { on: target.checked })
      : invoke("set_power", { keepAwake: page.querySelector("[data-power=awake]").checked, stopAtPercent: level ? Number(level) : null })), () => say("Saved."));
  });
  document.addEventListener("input", ({ target }) => {
    if (target.dataset.size) { S.draft = { ...(S.draft ?? pick(server())), [target.dataset.size]: Number(target.value) }; render(); }
    if ("image" in target.dataset) { S.form = { ...S.form, image: target.value }; render(); }
    if (target.dataset.choice === "who") { S.sharing.who = target.value; render(); }
    if (target.dataset.choice === "provider") pickProvider(target.value).then(render, complain);
    if ("system" in target.dataset) { S.form = { ...S.form, system: target.checked }; render(); }
  });
  document.addEventListener("visibilitychange", () => { if (!document.hidden) loop(); });
  loop();
}

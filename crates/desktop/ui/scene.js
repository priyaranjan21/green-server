"use strict";
// The house is the server: lit by day while it runs, dark at night while it sleeps.
// Each window is one real container, so an empty window means a free place.
const APP_ICONS = [[/postgres|mysql|maria|mongo|sql/, "database"], [/redis|valkey|memcache/, "zap"], [/nginx|httpd|caddy|apache|wordpress|ghost|web/, "globe"], [/kuma|grafana|prometheus/, "activity"]];
const appIcon = (image) => APP_ICONS.find(([pattern]) => pattern.test(image))?.[1] ?? "container";

const SKY = new Markup(`<div class="sky" aria-hidden="true"><div class="night"><svg class="stars" viewBox="0 0 1200 260" preserveAspectRatio="xMidYMin slice">${
  [[60, 40], [150, 92], [240, 28], [330, 70], [420, 110], [505, 34], [590, 84], [680, 26], [760, 120], [850, 48], [930, 88], [1010, 30], [1090, 74], [1160, 118], [200, 150], [470, 170], [1120, 170], [30, 130]]
    .map(([x, y], i) => `<circle cx="${x}" cy="${y}" r="${i % 3 ? 1.6 : 2.6}"/>`).join("")}</svg></div>
  <i class="sun"></i><i class="moon"></i>
  <svg class="cloud a" viewBox="0 0 160 54"><path d="M24 54a20 20 0 0 1 2-40 34 34 0 0 1 62-6 25 25 0 0 1 36 14 16.500 16.500 0 0 1 12 32z"/></svg>
  <svg class="cloud b" viewBox="0 0 160 54"><path d="M24 54a20 20 0 0 1 2-40 34 34 0 0 1 62-6 25 25 0 0 1 36 14 16.500 16.500 0 0 1 12 32z"/></svg>
  <svg class="hills" viewBox="0 0 1200 150" preserveAspectRatio="none"><path class="far" d="M0 90C160 20 330 24 520 78s330 40 680-34v106H0z"/><path class="near" d="M0 122c220-58 420-44 640-12s380 8 560-26v66H0z"/></svg></div>`);

const ROOF = new Markup(`<svg class="roof" viewBox="0 0 520 124" aria-hidden="true">
  <g class="smoke"><circle cx="412" cy="8" r="7"/><circle cx="412" cy="8" r="9"/><circle cx="412" cy="8" r="11"/></g>
  <path class="stack" d="M392 22h40v72h-40z"/><path class="stack shade" d="M416 22h16v72h-16z"/><path class="cap" d="M386 15h52v11h-52z"/>
  <path class="tiles" d="M8 116L196 26a14 14 0 0 1 6-1.500h116a14 14 0 0 1 6 1.500l188 90z"/><path class="tiles shade" d="M318 24.500a14 14 0 0 1 6 1.500l188 90H392L292 24.500z"/>
  <path class="ridge" d="M8 116h504a6 6 0 0 1 0 8H8a6 6 0 0 1 0-8z"/>
  <circle class="cap" cx="260" cy="74" r="23"/><circle class="pane" cx="260" cy="74" r="17"/><path class="cap" d="M258.500 56h3v36h-3zM242 72.500h36v3h-36z"/></svg>`);
const DOOR = new Markup(`<svg class="door" viewBox="0 0 120 74" aria-hidden="true"><path class="step" d="M14 66h92v8H14z"/><path class="frame" d="M30 66V28a30 26 0 0 1 60 0v38z"/><path class="leaf" d="M36 66V29a24 21 0 0 1 48 0v37z"/><path class="pane" d="M46 32a14 13 0 0 1 28 0v6H46z"/><circle class="knob" cx="76" cy="50" r="3"/></svg>`);
const BUSH = new Markup(`<svg class="bush" viewBox="0 0 90 44" aria-hidden="true"><path d="M4 44a18 18 0 0 1 14-28 22 22 0 0 1 42-4 18 18 0 0 1 26 32z"/><path class="shade" d="M60 12a18 18 0 0 1 26 32H52a30 30 0 0 0 8-32z"/></svg>`);

const scene = (state, words, rooms) => html`<div class="scene ${state}">${SKY}<div class="say">${words}</div>
  <div class="house">${ROOF}<div class="walls"><div class="rooms">${rooms}</div>${DOOR}</div>${BUSH}</div></div>`;

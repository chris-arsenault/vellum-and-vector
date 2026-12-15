# 0033 — Server execution and a typed Python backend

Accepted 2026-12-15. Replaces the browser execution portions of ADRs 0015,
0017 and 0026. Their GIS and generation storage boundaries still apply.

The editor renders published maps and submits commands over HTTP. A hosted
workspace keeps its authenticated access policy. The LAN service keeps its
existing network boundary. Removing local execution ends access to browser-only
saves in the editor without modifying the browser's stored files.

A shared browser engine required a second storage adapter and WASM builds for
every frontend release. Keeping that path would also require a browser runtime
for Python or a second implementation of the generation rules.

Move application and generation logic into strictly checked Python in stages.
Keep working Rust implementations until each replacement serves its consumers.
Use typed bulk bindings for native computational libraries. Keep a single
schema owner per client contract and preserve published revisions, stage
resumption, private generation data and GIS-only viewing throughout the port.

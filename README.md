# Vellum & Vector

A web atlas for creating fictional worlds for tabletop roleplaying, from continents and
regions to settlements, caves and interiors. Creators generate geography, refine regions
into independent maps that share coordinates, and draw real-scale and authored maps by
hand. The browser displays and edits maps. The hosted service or a LAN server
runs generation and stores the maps.

The [Python backend](docs/architecture.md#native-boundary) handles map requests,
editing and publication. It calls Rust libraries for computation through PyO3.
Earlier browser-only saves [stay in their original browser profile](docs/using-the-atlas.md#saving-the-library-and-jobs).

## Generator development

Run `make` to build and check Copperhead. Use `make test` for the tests alone.
The [development guide](docs/development.md) covers the science harness and
the local atlas. New worlds use Copperhead for continental and regional geology.
Use `make ENGINE=v2 local-up` to enable the V2 generator as well, for comparing worlds.

## Quickstart

Use the Node version in `.node-version` and the pnpm version pinned in
`frontend/package.json`. To run the backend locally, install the
[server toolchains](docs/development.md#toolchains) and start Docker.
Run the following from the repository root.

```sh
pnpm install --frozen-lockfile
ATLAS_LOCAL_HOST=127.0.0.1 ATLAS_LOCAL_PORT=44138 make local-up
pnpm dev
```

Vite prints the local URL and proxies `/api` to `127.0.0.1:44138`. If you
already have a running LAN backend, skip `make local-up` and set
`ATLAS_DEV_SERVER` to its URL before starting Vite. To run the checks, use

```sh
make ci check-web rust-check
```

Toolchains, focused tests and browser scenarios are in the
[development guide](docs/development.md).

## Documentation

| Topic                                     | Link                                                     |
| ----------------------------------------- | -------------------------------------------------------- |
| Using the atlas                           | [docs/using-the-atlas.md](docs/using-the-atlas.md)       |
| Required product behavior                 | [docs/product-spec.md](docs/product-spec.md)             |
| Architecture                              | [docs/architecture.md](docs/architecture.md)             |
| Generation                                | [docs/generation.md](docs/generation.md)                 |
| Development                               | [docs/development.md](docs/development.md)               |
| Deployment                                | [docs/deployment.md](docs/deployment.md)                 |
| LAN backend                               | [docs/lan-backend.md](docs/lan-backend.md)               |
| Architecture decisions                    | [docs/adr/README.md](docs/adr/README.md)                 |
| Backlog                                   | [docs/backlog.md](docs/backlog.md)                       |
| Changelog                                 | [CHANGELOG.md](CHANGELOG.md)                             |
| Agent guide                               | [AGENTS.md](AGENTS.md)                                   |
| Every document, including historical ones | [docs/README.md](docs/README.md)                         |

## License

Project code is under the [MIT license](LICENSE), except the Rust naming port in
[`crates/atlas-names`](crates/atlas-names/LICENSE), which carries the PolyForm
Noncommercial 1.0.0 license.

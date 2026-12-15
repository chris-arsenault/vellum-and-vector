# Vellum & Vector

A web atlas for creating fictional worlds for tabletop roleplaying, from continents and
regions to settlements, caves and interiors. Creators generate geography, refine regions
into independent maps that share coordinates, and draw real-scale and authored maps by
hand. Generation and storage run together on the hosted or LAN backend.

## Quickstart

Use the Node version in `.node-version` and the pnpm version pinned in
`frontend/package.json`. From the repository root:

```sh
pnpm install --frozen-lockfile
ATLAS_LOCAL_HOST=127.0.0.1 ATLAS_LOCAL_PORT=44138 make local-up
pnpm dev
```

Vite prints the local URL. The local atlas uses Docker and a Python server with a Rust extension. Vite proxies /api to 127.0.0.1 on port 44138 by default. Set ATLAS_DEV_SERVER to use a different running backend. Check a change with:

```sh
make ci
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

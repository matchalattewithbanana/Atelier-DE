# Independent output route planning

The native KMS inventory now includes a read-only expansion plan for connected, currently unbound connectors. It excludes existing connector/encoder bindings, active or mode-bearing CRTCs, CRTCs referenced by any plane, and primary planes with any CRTC or framebuffer binding. Candidate planes must support XRGB8888 and the candidate CRTC; encoders must advertise compatibility with that CRTC and be unbound. A connector needs an advertised positive mode within the existing 16-million-pixel allocation bound. The plan never claims or modifies those resources.

The planner groups candidates by connector, orders groups by constraint count and ID, and searches for a maximum-cardinality set with distinct encoders, CRTCs and primary planes. Each recursive step either selects one non-conflicting candidate or skips that connector. Branch-and-bound prunes when remaining connectors cannot improve the best count. Input is capped at 32 candidate-bearing connectors and 4096 candidates, with a 100,000-node search budget. Exhausted searches return a valid best-known partial plan explicitly marked non-exhaustive, not a claimed optimum. Worst-case search is exponential without the budget; space is bounded by the candidate input and recursion depth.

Run from the existing spare local text TTY:
```sh
cargo run --locked -p atelier-compositor --features native-kms -- --check-kms
```

Five tests cover a non-greedy assignment, each resource conflict, deterministic ordering and duplicates, bounded partial search, and invalid/empty inputs. Existing scanout is not displaced. Descriptor-local capabilities are enabled for property queries; no mode, framebuffer or plane configuration is applied. Encoder compatibility is advisory, and advertised modes and independent resource IDs do not prove bandwidth, modifier or atomic feasibility. Simultaneous TEST_ONLY, fresh descriptor identity, output resource reconstruction and physical acceptance remain outstanding. The live single-output backend is unchanged.

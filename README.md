# Motor

Personal Rust game engine used by **Astral Clash** (1v1 VRM fighter) and **Carmine Poker** (heads-up hold'em). Custom stack: **wgpu 30** + **winit 0.30** + **glam**, native (Vulkan/Metal/DX12) and WebGPU PWA.

Not Bevy. Games own gameplay; Motor owns scene math, assets, GPU frame graph, and the shared window session.

## Crates

| Crate | Role |
|-------|------|
| `motor-core` | Scene, camera, skin/anim, VFX emitters (no GPU) |
| `motor-gpu` | Cull, shadows, HDR+MSAA, bloom, particles, skinned chars, 2D UI |
| `motor-assets` | VRM/VRMA, glTF/GLB, FBX → `.mclip` |
| `motor-runtime` | Shared `GpuSession` (surface, resize clamp, present) |
| `motor-app` | Desktop scene viewer (`cargo run -p motor-app`) |
| `arena` | Astral Clash game (native + wasm) |
| `arena-net` / `arena-match` | Online protocol + Axum matchmaker |

## Consumers

```
Carmine Poker  ──path──► motor-core / motor-gpu / motor-assets / motor-runtime
Astral Clash   ──path──► arena ──► motor-* + arena-net
astral-onchain ──path──► arena (chain_authority presentation)
```

Sibling checkouts expect `../motor` next to `carmine` and `astral-onchain`.

## Quick start

```bash
# Native viewer
cargo run -p motor-app --release

# Astral Clash desktop
cargo run -p arena --release

# Tests + clippy (native)
cargo test --workspace
cargo clippy --workspace -- -D warnings
```

Wasm build uses the Docker/`web/` PWA path (see `.github/workflows/ci-deploy.yml`).

## Frame graph

1. Compute cull + particles  
2. Shadow (sun)  
3. HDR scene (MSAA) + characters  
4. VFX over depth  
5. Bloom  
6. Tonemap (+ grade / FXAA)  
7. UI  

## Embed a game

1. Build a `motor_core::Scene`.  
2. `GpuSession::open(display, window, &scene).await?`.  
3. Each frame: build `FrameView`, call `session.render(&frame)`.  
4. Use `session.engine` for characters, UI, stage swaps.

## License

MIT OR Apache-2.0

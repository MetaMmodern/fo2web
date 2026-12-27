# Current issues

- Confirm the revised support dialog and launcher button styling on FlatOut2.online.
- Verify Xbox controller behavior on iPad; menus, racing, and force feedback are user-confirmed on the tested macOS/Chrome setup. Controller-button menu prompts are not implemented.
- Keyboard steering feels sticky and causes oversteering compared with the original game; touch arrow steering may have the same problem. Investigate input timing and the original steering shaping; touch buttons currently enforce a 150 ms minimum press.
- Parked rendering-parity follow-up: the post combination pass derives its half-texel UV offset from logical 1280×1024 dimensions rather than the physical 3072×1920 texture, leaving a 0.7 × 0.4375 source-texel sampling discrepancy. See docs/PIX_RENDERING_ANALYSIS.md.
- Parked GPU validation follow-up: the final Fields capture records 12 submissions referencing destroyed `blit rect 3072x1920` temporary textures. Determine whether these originate in game-frame submission or GPU Inspector capture before changing resource lifetimes. See docs/PIX_RENDERING_ANALYSIS.md.
- Configure a CDN for the production server when it becomes worthwhile; the server load and security audit is otherwise complete.
- Multiplayer search, joining, hosting, and racing have been verified for browser guests, remote players joining a browser host, and same-LAN players joining a browser host. However, players occasionally see “no players left” just before a race starts; investigate this intermittent failure.
- Bloom extraction now works, but comparison with the original still shows weaker highlight whitening and glow spreading, especially on the sunlit road and grass. Investigate the remaining bloom, colour, and sunbeam differences through the game's effect/API path rather than adding a replacement shader. PIX for DirectX 9 can provide a per-API-call frame breakdown from the original for exact comparison.
- Compare any remaining ground-detail harshness against the original at matched resolution and camera position. Full mip chains and mip uploads are now runtime-verified, and the supplied screenshot shows smoother distant road detail; overall visual parity remains unconfirmed.
- Mobile browsers experience freezes and audio crackling. The Android trace and runtime log show GPU queue stalls at race entry and high game-thread time during racing. Turning off 4× antialiasing made racing slightly smoother and the user no longer noticed race audio stutter, though FPS occasionally dropped to 15. Lowering resolution scale to 50% improved racing further, with rare FPS drops still reported. Behavior in menus and multiplayer remains open.
- On low graphics settings, menu text is sometimes misaligned.
- On low graphics settings, text looks jagged; compare it with the original game.
- On low graphics settings, the audio popup text overflows its container; compare it with the original game.
- Intro video frame-rate drops are no longer observed; monitor for recurrence.
- Widescreen support is postponed; the game intentionally uses its original 4:3 presentation for now. Previous experiments are recorded in `recomp/FLATOUT_WIDESCREEN.md`.
- The Android install prompt identifies the site as Underground 2 Revived. The web app manifest now uses FlatOut 2 branding; confirm the prompt on Android after deployment.

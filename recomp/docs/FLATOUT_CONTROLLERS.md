# FlatOut controller bridge

## Confirmed failure and static findings

On macOS 15 / Chrome 159 an Xbox Wireless Controller is exposed with the
standard Gamepad API mapping and both `dual-rumble` and `trigger-rumble`
actuators. The user now confirms movie skipping, tested menus, racing, and
force feedback work on the tested setup after selecting the gamepad in the
game's own control settings.

Use the canonical clean assets at `/Volumes/transferbuf/FlatOut 2`, not the
modded Program Files installation (see `docs/DATA_SOURCE.md` at repo root).
The local server command from repo root is `recomp/web/start-flatout.sh --dev`.
The user reports the same controller failure after correcting the data source;
the language difference is not a controller-code change.

The shared bridge was written for NFS Underground 2, not FlatOut:

- FlatOut's `sub_0055b240` calls `sub_005612c0` during input setup.
  The latter calls `EnumDevices(DI8DEVCLASS_GAMECTRL, sub_005614c0, ..., 1)`.
- `sub_005613b0` creates up to two devices in `0x8d8178/0x8d817c`.
  `sub_005612c0` copies these to its input object at `+0x2450/+0x2454`.
- The browser may not expose the controller until a button is pressed,
  after that enumeration. The NFS bridge previously withheld its virtual
  device and wrote NFS's `0x8364e8` rescan flag. That is not FlatOut's rescan.
- FlatOut sets DirectInput axes to -10000..10000 in `sub_00561590`, and
  polls DIJOYSTATE2 in `sub_00561610`. It enumerates force-feedback
  actuator axes at startup in `sub_005612c0`.

The subsequent user log (`localhost-1798205465290.log`) confirms startup
enumeration, device creation, setup and DIJOYSTATE2 button delivery now work,
but the user still observes no response. Static analysis identified the next
missing API: `sub_0055e190` calls `BuildActionMap` (hardware defaults), then
`GetObjectInfo(BYID)` to create native bindings. The bridge returned
`DIERR_UNSUPPORTED`, leaving the keyboard-default clone that the game saves
as its pad profile. A later run can load that clone without calling
`BuildActionMap` again.

## Implemented boundary

For `FLATOUT2`, `runtime/dinput_pad.c` offers a stable virtual device before
a physical controller becomes browser-visible, unless controller support
is explicitly off. Disconnects return neutral input instead of NFS's
device-loss/rescan sequence, including with the shared `hotplug` setting.

The virtual device implements force-feedback effects from startup, subject
to the rumble setting; actual motor delivery still requires a browser actuator.
NFS-specific channel lookups, profile hooks, menu-key emulation, rescan writes,
and car-jolt rumble are disabled for FlatOut. No replacement driving physics,
keyboard-emulated controller bindings, or invented crash-rumble source is added.
The existing effect mixer translates native DirectInput effects to dual-rumble;
that translation is not a claim of exact original force-feedback parity.

The FlatOut virtual device now resolves the exact 13 driving semantics used
by its defaults generator. LX steers; RT/LT are separate gas/brake axes;
X is handbrake, A nitro/eject, Y camera, RB/LB gears, B look back,
View reset, Menu pause, and right-stick click player list. The combined-pedal
semantic is unmapped. Trigger axes rest at the maximum, matching the native
pedal bindings' +10000-to--10000 range.

`fo2_controller.c` wraps the native saved-map loader: only a virtual pad's
complete, untouched keyboard-default clone is rejected. The original caller
then regenerates and saves controller defaults; customized bindings and
keyboard/foreign-device profiles are not rejected. No save files are deleted.
FlatOut stores **guidProduct**, not guidInstance, in its native controller at
`+8`: `sub_005613b0` copies product GUIDs to collection `+0x464c`, then
`sub_0055d1b0` copies one into the controller. Virtual-controller ownership is
therefore checked through controller `+0x7a0/+0x7a4` (collection/slot) and
collection `+0x4674`, not by comparing that product GUID with an instance GUID.
The earlier instance-GUID test prevented fallback repair and last-device
identification; regression fixtures now use native product GUIDs.

Menu support is integrated separately at the original input manager's
pressed/held action queries, scripted-menu raw-key predicates, and its queued
UI events. A confirms, B/Menu backs
out, and D-pad/left stick navigate. This is a port-added controller menu
mapping, not proof of original PC/console menu parity. No OS keyboard messages
or key arrays are manufactured; gameplay's action map remains independent.

`localhost-1798206267528.log` and the user's report locate two missed paths:

- The blocking movie player `sub_004c8520` does **not** call the normal manager
  poll `sub_00550190`. It directly polls devices with `sub_0055b490`, then asks
  `sub_00550270` for skip actions (including action 8). Sample after the normal
  manager poll, and separately at the movie calls returning to `0x4c85a5` and
  `0x4c8695`. Do not sample at every low-level device poll.
- Manager `+0x2c` enables **queued UI input**, not just text entry. Polling
  predicates intentionally return zero in that mode. Focused controls
  (`sub_005490b0`, `sub_0052be00`) consume 16-byte events through the native
  ring. The bridge now calls the original enqueue routine `sub_00550350` with
  non-character navigation/confirm/cancel events. That routine owns ring
  capacity and wrapping; the adapter preserves the caller's full CPU state.
  Directions repeat only when the native repeat flag at `+0x14` permits it,
  after 350 ms and every 90 ms, with no backlog bursts. Confirm/cancel never
  repeat, and a held A crossing the mode transition does not confirm twice.

`localhost-1798207284762.log` confirms movie skipping now works, and native
driving-map regeneration is reached, but the user reports no menu input after
the movies. Static inspection found the shared low-level poll also runs during
controller snapshots (`sub_0055e6a0`, return `0x55e6b2`). Sampling every call
can erase a pending press before its UI consumer. The latest patch restores
the main manager sampling boundary and restricts low-level sampling to the
two movie call sites. Snapshot/housekeeping polls do not change menu state or
enqueue UI events. The native device is not reset/recreated by this patch.
This candidate fix still requires runtime confirmation.

`localhost-1798207772032.log` and the user confirm the sampling-boundary fix
retains movie skipping but does not restore menus. A separate regression was
found statically: `sub_004a8940` calls `sub_004a87f0`, which reads Enter, Escape
and arrows via `sub_005503f0` and dispatches script actions 8..13 through
`sub_00462b20` / `sub_00539310`. These are not the movie's action-query calls.
The raw-key wrapper was incorrectly removed during the movie/queue patch.
It is now restored, preserving native keyboard results and using the same
sampled press edges without touching key arrays. It is not gated by `+0x2c`,
matching the original raw predicate. Delete is deliberately not mapped.
Scripted-menu behavior after this restoration remains runtime-unverified.

The subsequent user report and `localhost-1798208081128.log` confirm all
tested menus work after restoring the raw-key bridge, but not race controls.
No claim of analog driving or vibration verification follows from menu input.
Static inspection shows `sub_0045dce0` initially assigns player `+0x32c` from
the saved index at `[0x69c2d0]+0x34`. `sub_0045f9f0` similarly uses that index
when its requested index is -1. Neither uses manager `+0x10` (last-used menu
device). Existing logs do not establish which controller was assigned.
Read-only wrappers now log up to eight assignments, the saved/requested
indices, assigned controller/vtable, owned virtual pads, raw axes, and their
20 native binding records. They do not change selection, bindings or saves.
The race failure still needs diagnosis from one user run.

`localhost-1798208402769.log` confirms the device-selection mismatch:
`create-player` and `assign-player` both report `saved=0` and the keyboard
controller (`vtable=0x67b818`). Device index 1 is the owned virtual pad
(`vtable=0x67b920`) with populated native driving bindings. `last=1` and even
`preferred=1` do not change the saved index used by these player assignments.
The next verification is selecting the pad in the game's own control settings,
not the browser's player-1 selector, then entering a race. No automatic
device-selection override has been implemented; driving and motors remain
unverified even though this selection mismatch is established.

The user subsequently confirmed racing works after selecting the gamepad.
The saved keyboard index was the blocking race issue, not absent pad bindings.
The bridge deliberately did not overwrite that saved selection when a pad was
used in menus. Persistence across restarts and physical vibration are not
established by this confirmation.

The user later explicitly confirmed force feedback also works on the tested
setup. This verifies physical vibration there, not exact force-feedback parity
or iPad/browser actuator support.

## Controller-button prompts research

The standalone FlatOut2ControllerSupport plugin implements input hooks, not
button-glyph rendering:
https://github.com/gaycoderprincess/FlatOut2ControllerSupport/blob/main/main.cpp

PCGamingWiki lists Xbox/PlayStation button prompts for the updated Steam,
ZOOM Platform and Epic releases:
https://www.pcgamingwiki.com/wiki/FlatOut_2#Input

The June 2025 controller update added modern controller support, and users in
the developer's pinned thread explicitly report Xbox-style menu prompts:
https://steamcommunity.com/app/2990/discussions/0/838346115741922384

This does not establish an equivalent hidden setting in our original 1.2
executable, or compatibility of those updates with this recompilation. No
verified standalone prompt-only mod for our build was found in this search.
Using newer release code/assets would require compatibility investigation;
no executable or asset replacement has been made.

## Verification

Standalone synthetic tests (no running game):

```sh
clang -O1 -g -fsanitize=address,undefined -Iruntime \
  tests/fo2_dinput_pad_unit.c -o out/fo2_dinput_pad_unit
out/fo2_dinput_pad_unit
out/fo2_dinput_pad_unit hotplug
out/fo2_dinput_pad_unit off
```

These cover startup enumeration without a physical pad, late connection,
proportional sticks/triggers, buttons/POV, reconnects, effect creation and
mixing, native action-map objects, narrow fallback-profile repair, menu query
edges/held state/hysteresis, movie polling without the normal manager poll,
poll-to-queue transitions, event payloads, CPU-state preservation, direction
repeat, scripted-menu raw queries for all six mapped keys in both queue modes,
native raw result preservation, no held-confirm repetition or synthesized
Delete, key-array preservation, snapshot polls preserving pending presses, multiple low-level polls
inside one manager tick, native product-GUID ownership, explicit disable settings, and unchanged
NFS address ranges. Guest event callbacks in these tests are synthetic: the
tests do not verify the live UI consumers, game bindings or physical motors.

For one user-run diagnostic, start a fresh game at:

```
http://localhost:8080/?env=FO2_PAD_TRACE=1
```

The backend must use `--dev`. `[fo2-pad]` logs are bounded independently for
enumeration (8), creation (8), setup (40), state/button transitions (32),
effect calls (24), and nonzero motor changes (16).
Native action-map construction (8), fallback-profile regeneration (4), and
menu pressed transitions (24) have their own bounds.
UI delivery-mode transitions (12) and queued events (24) have separate bounds.
Successful scripted-menu raw queries have their own bound (24).
Race assignments and their device/binding dumps are bounded to eight.

Movie skipping, tested menus, basic racing after selecting the gamepad, and
physical force feedback are user-confirmed on the tested setup. Still
unverified: selection persistence, detailed analog/force-feedback parity, and
all iPad behavior. Controller-button menu prompts are not implemented.

## Touch-device overlay switching

The frontend uses one last-active-input decision for menu/race touch controls
and the page's touch-menu button. `PadPoller.lastUse` records physical button
presses and stick/trigger movement greater than 0.25 outside the neutral region.
Connecting a controller establishes its axis baseline, not activity. Returning
to neutral does not count as fresh use; synthetic touch-pad state is excluded.
An unchanged held input cannot steal visibility back after a touch.

Touch on the game surface restores controls immediately, without changing the
device's touch layout or the game's saved racing-device selection. Hiding the
controls releases their keys, buttons and steering, and removes their synthetic
pad contribution. The hidden state survives transitions between menus and races.

Standalone tests use the real poller and touch-controls code with synthetic
gamepads and a minimal DOM, not a game session:

```sh
cd recomp/web
node --test test/touch-gamepad.test.mjs test/hidpad.test.mjs test/wheel.test.mjs test/page-lifecycle.test.mjs
npm run check
npm run build
```

These cover menu/race transitions, immediate touch restoration, idle connection,
small drift, trigger-only activity, held input, disconnects, input release on
handover, and preservation of real driving-axis values. The user confirmed
controller/touch overlay switching works in the production deployment on
Android Chrome. iPad verification remains pending.

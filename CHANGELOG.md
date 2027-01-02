# Changelog

## Unreleased
- Workshop scripts can now use `String Length`, `String Contains`, `String Slice`, `String Replace`, `Char In String`, `Index Of String Char` and `Array Slice`.
- Career reports now separate rejoined participants from their earlier intervals in the same match.
- Career reports now retain the last 32 successful participation keys across restarts and support retrying failed writes.

- Soldier: 76's Biotic Field is now sent to other players at the place it opens, without the shooter's private canister ID. It also names its team and owner.
- Players who join late now receive the movement block of placed entities that carry `STU_50BA775C`, such as an open Biotic Field.
- Login and Arcade now resolve seasonal event aliases in the same order and reject out-of-range event IDs.
- Source-available Rust server workspace derived from ORPHEUS covering networking, ECS simulation, StateScript VM, scripting, collision/navigation, and runtime tooling.
- Navigation now retries when a tactical detour reaches the wrong floor at the destination.
- Bots discard outdated return paths when scripted movement takes over and check the remaining route before resuming.
- Automated workspace quality gates (`code_quality_gates`), behavior fixtures, and reviewed mechanism decision register (`docs/fusion/README.md`).
- Scenes requiring encounter voices now report missing or mismatched voice tables during preparation.
- CLA, code style guidelines, and streamlined developer documentation.
- StateScript keyed writes now update the first matching entry or append a new key in order.
- Nested StateScript messages now restore the calling receiver’s parameters and health context even when delivery fails.
- Killing a target no longer freezes the killer: the one-second follow-up that notifies the victim's team-mates now resolves instead of stopping the killer's StateScript.
- **Practice Range casts and deployables**: Rebounding projectiles retain a single prediction identity for the caster; Dynamite settles on the floor and its landing timer retires it; Mei's ultimate uses the same prediction path. Sentry Turrets stay at the point of impact, Teleporter pads accept `interact` from allies in both directions, Shadow Step reaches the confirmed marker, Ice Wall columns expire together, and recasting Barrier Projector replaces the caster's previous dome.
- **Headless hero regressions and portable checks**: Added [86 synthetic regressions for ten heroes](docs/HERO_HEADLESS_TESTS.md) covering movement, weapon fire, deployables, status effects, and damage settlement, plus 9 offline checks for the live suite. Bounded loopback waits in headless UDP tests without advancing simulation time, and scoped Windows launcher imports to Windows.

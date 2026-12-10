# carvepath-addon

For [SolidCraft](https://github.com/tangency-labs/solidcraft) plugins that make
[Carvepath](https://github.com/CAMCarve/Carvepath) toolpaths. An add-on draws its sketches, then
runs Carvepath's toolpath forms from inside its own run, as each form's OK would. Each toolpath is
then one Carvepath made itself: drawn, timed, and editable or redrawable from its Toolpaths panel.

Needs **Carvepath 0.3.0** or newer (its Tool › None choice) and SolidCraft 0.59.0.

## Use

```toml
[dependencies]
carvepath-addon = { git = "https://github.com/CAMCarve/carvepath-addon", tag = "v0.6.0" }
```

Implement `Host` over your plugin's `commands::run`, then:

```rust
let cp = Carvepath::new(CARVEPATH_DIR); // Carvepath's installed folder, set at build time
let requests = vec![Request::new("profile", "MY_Outlines", json!({
    "name": "Door Profile", "depth": 19.0, "side": "outside", "tool_diameter": 6.35,
}))];
if let Some(w) = cp.remove_stale(&mut host, &OURS, &making)? { warnings.push(w) }
match cp.approvals(&mut host, &requests)? {
    Ok(approvals) => { /* draw the sketches, then */ cp.make(&mut host, &requests, &approvals, |request| picks_for(&request.sketch))?; }
    Err(warning) => warnings.push(warning),
}
```

Requests are written in mm and name no Tool Database tool. The crate converts them for an inch
Job Setup. The add-on gives each sketch's picks: `picks` for closed shapes (profile, pocket,
chamfer), `curve_picks` for lines (fluting, quick-engrave), by the ids the drawing commands return.

## What SolidCraft allows

- `plugin.run` takes an installed plugin only by its folder's full path, and no command a plugin
  may run reports it, so the add-on is told it when it is built. SolidCraft issue #29840 asks for
  a way to run a plugin by its id.
- Any host command that fails ends the add-on's whole run and undoes it, so everything that
  could fail is checked first: Carvepath installed, every form found, the 256-command budget.
- A plugin run from another plugin reaches no folder, and SolidCraft fills the fields a caller
  leaves out from the form's hook. So every request names Tool › None.

## License

Apache-2.0

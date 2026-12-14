# Workspace affinity and migration policy

The existing four global workspace IDs are retained. The affinity policy owns workspace-to-output association and one visible workspace per live output; Smithay owns live output identity. On attachment, an output takes an otherwise hidden workspace, preferring one it owns. On removal, orphaned workspaces transfer to the first surviving output without displacing its active workspace. With no outputs, workspace IDs remain but none is visible. Outputs beyond four have no assigned visible workspace.

The current live single-output path uses the same policy for workspace switching, but does not apply multi-output migration to window geometry or render targets. The topology model is tested independently. Live hotplug, workspace visibility on multiple monitors, offscreen placement recovery, device binding, output identity across reconnects and hardware acceptance remain future work.

Parking a window is no longer treated as destroying it: task identity, special placement and floating coordinates survive. Workspace switches remember the last focused task and restore it if still present, otherwise use the existing topmost fallback. Destroyed tasks invalidate remembered focus. Existing input-grab restrictions and protected-session checks remain.

Tests: five topology cases and two private XDG wire workspace lifecycle cases. No real hardware or multi-monitor rendering claim.

# sw_inspector_ui

The inspector of the selection and the item table, driven by the shared view.

Layer `ui`. It draws what the right panel says while nothing is picked. What a widget gives the panel to show goes through
`sw_panels::inspected`, so no crate of this layer names another for it. The item table is not written yet: the crate map
(`crates.toml` at the root) reserves its dependencies.

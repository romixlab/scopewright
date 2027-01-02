# sw_charts

A chart from its description as JSON: what is read from its numbers, and its picture as SVG, PDF or PNG.

Layer `commands`. The commands `charts.*` (`sw_charts_api`) and `scopewright chart` both draw through it. The kinds of charts
and the description are vhrd_egui's `ve_chart_doc`. The description may name files; the caller says which path a name
leads to, and whether it may be read at all.

`ChartsArea` is the area `charts`: the app gives it a `ChartHost`, which says where charts are made and which files a caller
may name.

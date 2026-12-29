# sw_plot_curves

The curves of other tables in a plot, the scale and the shift of each curve, and the plot as a layout keeps it.

The plot of eventfull draws every curve from every table, by the same column names, and knows no scale and no shift.
`arrange` gives it views of the tables instead: each has every curve of the plot as a column, empty where the curve is of
another table, and scaled and shifted where a person asked for it. The tables themselves never change, and the exact cells
are read from them.

`Plan` holds all of it for one plot: the changes a person makes (`Edit`), what became of each curve added (`Standing`), the
levelling of the curves (`Level`) and the document for the layout.

Layer `domain`. It opens no table: whoever calls it gives them. It draws nothing.

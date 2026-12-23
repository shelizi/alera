# GPUI resource monitor

Hover the memory and running-session indicator (next to the branch selector) in the status bar to peek at Resource Manager, or click it to pin the panel, matching Classic's entry point.
The chip shows total Alera memory and running session count. The totals strip shows Alera CPU and memory totals plus machine RAM share, logical cores, and machine memory. Project, workspace, and running terminal rows sit in an aligned tree above a separate Alera section for GPUI and Runtime Host, with read-only workspace tab assessment and Host saved-link checks below. CPU is expressed as a percentage of machine capacity.

Choose CPU or Memory in the column header to sort within each level. A hyphen indicates missing data
or a CPU sample that is still warming up. Group totals include measured
running sessions only. Each memory sparkline draws a polyline over its own recent range.
The panel is read-only and cannot terminate processes.

GPUI requests the authenticated Runtime Host's existing resources.snapshot
through the matching Alera CLI. Polling is sequential, with a two-second
interval when open or warming up and fifteen seconds when closed. A missing
or incompatible CLI or Host leaves the panel unavailable. The monitor never
starts a Host. Samples attributed to another frontend PID are discarded.

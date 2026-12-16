# GPUI resource monitor

Click the CPU and RAM indicator in the status bar to open Resource Manager.
The chip shows Alera totals. The system line reports logical cores and machine
memory. The Host and GPUI rows are separate from project, workspace and
running terminal rows. CPU is expressed as a percentage of machine capacity.

Choose CPU or RAM to sort within each level. A dash indicates missing data
or a CPU sample that is still warming up. Group totals include measured
running sessions only. Each memory sparkline uses its own recent range.
The panel is read-only and cannot terminate processes.

GPUI requests the authenticated Runtime Host's existing resources.snapshot
through the matching Alera CLI. Polling is sequential, with a two-second
interval when open or warming up and fifteen seconds when closed. A missing
or incompatible CLI or Host leaves the panel unavailable. The monitor never
starts a Host. Samples attributed to another frontend PID are discarded.

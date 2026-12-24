# cmdime-core

What CmdIME decides, without the parts that touch the system: which key press is a tap, a double tap or a
chord, which slot a source belongs to, which rule applies, and what is written to the settings file.

The crate reads no clock, no files and no system state. The caller passes in what happened and when, and
carries out what comes back. It holds no key or address content.

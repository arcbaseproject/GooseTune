PREFIX ?= /usr
.PHONY: all test install uninstall
all:
	scripts/build
test:
	scripts/test
install:
	install -Dm755 build/goosetune $(DESTDIR)$(PREFIX)/bin/goosetune
	install -Dm755 tools/goosetune-profile $(DESTDIR)$(PREFIX)/bin/goosetune-profile
	install -Dm755 tools/goosetune-settings $(DESTDIR)$(PREFIX)/bin/goosetune-settings
	install -Dm755 tools/goosetune-device $(DESTDIR)$(PREFIX)/bin/goosetune-device
	install -Dm755 tools/goosetune-diagnostics $(DESTDIR)$(PREFIX)/bin/goosetune-diagnostics
	install -Dm755 helper/goosetune-helper $(DESTDIR)/usr/libexec/goosetune-helper
	install -Dm644 helper/goosetune_kernel.py $(DESTDIR)/usr/libexec/goosetune_kernel.py
	install -Dm644 helper/goosetune_devices.py $(DESTDIR)/usr/libexec/goosetune_devices.py
	install -Dm644 packaging/org.goosetune.governors.policy $(DESTDIR)/usr/share/polkit-1/actions/org.goosetune.governors.policy
	install -Dm644 packaging/goosetune.desktop $(DESTDIR)$(PREFIX)/share/applications/goosetune.desktop
	install -Dm644 assets/goosetune.svg $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/goosetune.svg
uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/goosetune $(DESTDIR)$(PREFIX)/bin/goosetune-profile $(DESTDIR)$(PREFIX)/bin/goosetune-settings $(DESTDIR)$(PREFIX)/bin/goosetune-device $(DESTDIR)$(PREFIX)/bin/goosetune-diagnostics $(DESTDIR)/usr/libexec/goosetune-helper $(DESTDIR)/usr/libexec/goosetune_kernel.py $(DESTDIR)/usr/libexec/goosetune_devices.py $(DESTDIR)/usr/share/polkit-1/actions/org.goosetune.governors.policy $(DESTDIR)$(PREFIX)/share/applications/goosetune.desktop $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/goosetune.svg
.PHONY: dist
dist:
	scripts/dist

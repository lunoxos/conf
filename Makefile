PREFIX ?= /usr
DESTDIR ?=
BINDIR ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
MODULEDIR ?= $(DATADIR)/lunox/conf
APPLICATIONS_DIR ?= $(DATADIR)/applications
CARGO ?= cargo

LUCONF_BIN = target/release/luconf
APP_DESKTOP = data/org.lunox.Luconf.desktop
MODULES = $(notdir $(wildcard modules/*))

all: build

build:
	$(CARGO) build --release

test:
	$(CARGO) test --workspace

install:
	@if [ ! -x '$(LUCONF_BIN)' ]; then \
		echo "$(LUCONF_BIN) is missing: run 'make' as your user before 'sudo make install'" >&2; \
		exit 1; \
	fi
	install -Dm755 '$(LUCONF_BIN)' '$(DESTDIR)$(BINDIR)/luconf'
	install -Dm644 '$(APP_DESKTOP)' '$(DESTDIR)$(APPLICATIONS_DIR)/$(notdir $(APP_DESKTOP))'
	rm -rf '$(DESTDIR)$(MODULEDIR)'
	for module in $(MODULES); do \
		install -d '$(DESTDIR)$(MODULEDIR)/'"$$module"; \
		install -m644 "modules/$$module/$$module.desktop" '$(DESTDIR)$(MODULEDIR)/'"$$module/"; \
		for file in "modules/$$module"/*.ui; do \
			if [ -f "$$file" ]; then install -m644 "$$file" '$(DESTDIR)$(MODULEDIR)/'"$$module/"; fi; \
		done; \
	done

uninstall:
	rm -f '$(DESTDIR)$(BINDIR)/luconf'
	rm -f '$(DESTDIR)$(APPLICATIONS_DIR)/$(notdir $(APP_DESKTOP))'
	rm -rf '$(DESTDIR)$(MODULEDIR)'

.PHONY: all build test install uninstall

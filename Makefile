CARGO := cargo

# Install location: /usr/local when run as root, ~/.local otherwise.
# Override with `make install PREFIX=/some/where`.
PREFIX ?= $(if $(filter 0,$(shell id -u)),/usr/local,$(HOME)/.local)
BINDIR := $(PREFIX)/bin
DATADIR := $(PREFIX)/share
APPSDIR := $(DATADIR)/applications
ICONDIR := $(DATADIR)/icons/hicolor

BINS := carlson-smith-wayland-live-wallpaper carlson-smith-wallpaper-settings
DESKTOPS := resources/carlson-smith-wayland-live-wallpaper.desktop resources/carlson-smith-wallpaper-settings.desktop
ICON_NAMES := csw-live-wallpaper csw-wallpaper-settings
ICON_SIZES := 256 128 64 32

.PHONY: all release test screenshots install archinstall clean

all: release test screenshots

release:
	$(CARGO) build --release

test:
	$(CARGO) test --release --workspace

# Regenerates media/animated.gif and every media/screen-<theme>.png
# (requires the release build of the render examples).
screenshots: release
	python3 tools/gen_media.py

# Install binaries, icons and desktop entries. Each binary is staged under a
# temporary name and renamed into place, so this also works while an old copy
# is still running.
install: release
	install -d "$(BINDIR)"
	@for b in $(BINS); do \
		install -m 0755 "target/release/$$b" "$(BINDIR)/.$$b.tmp" && \
		mv -f "$(BINDIR)/.$$b.tmp" "$(BINDIR)/$$b" && \
		echo "installed $(BINDIR)/$$b"; \
	done
	install -d "$(APPSDIR)"
	install -m 0644 $(DESKTOPS) "$(APPSDIR)"
	@for size in $(ICON_SIZES); do \
		dir="$(ICONDIR)/$${size}x$${size}/apps"; \
		install -d "$$dir"; \
		for icon in $(ICON_NAMES); do \
			src="media/icons/$$icon.png"; \
			[ "$$size" = 256 ] || src="media/icons/$$icon-$$size.png"; \
			install -m 0644 "$$src" "$$dir/$$icon.png" && \
			echo "installed $$dir/$$icon.png"; \
		done; \
	done
	@command -v gtk-update-icon-cache >/dev/null 2>&1 && \
		gtk-update-icon-cache -q -t "$(ICONDIR)" 2>/dev/null || true
	@command -v update-desktop-database >/dev/null 2>&1 && \
		update-desktop-database -q "$(APPSDIR)" 2>/dev/null || true

# Build and install the Arch package from the included PKGBUILD. The build dir
# is kept out of the project's own src/ tree.
archinstall:
	BUILDDIR="$(CURDIR)/target/makepkg" makepkg -si

clean:
	$(CARGO) clean

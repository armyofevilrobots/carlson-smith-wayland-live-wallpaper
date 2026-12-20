CARGO := cargo

# Install location: /usr/local when run as root, ~/.local otherwise.
# Override with `make install PREFIX=/some/where`.
PREFIX ?= $(if $(filter 0,$(shell id -u)),/usr/local,$(HOME)/.local)
BINDIR := $(PREFIX)/bin

BINS := carlson-smith-wayland-live-wallpaper carlson-smith-wallpaper-settings

.PHONY: all release test screenshots install clean

all: release test screenshots

release:
	$(CARGO) build --release

test:
	$(CARGO) test --release

# Regenerates media/animated.gif and every media/screen-<theme>.png
# (requires the release build of the render examples).
screenshots: release
	python3 tools/gen_media.py

# Install both binaries. Each is staged under a temporary name and renamed
# into place, so this also works while an old copy is still running.
install: release
	install -d "$(BINDIR)"
	@for b in $(BINS); do \
		install -m 0755 "target/release/$$b" "$(BINDIR)/.$$b.tmp" && \
		mv -f "$(BINDIR)/.$$b.tmp" "$(BINDIR)/$$b" && \
		echo "installed $(BINDIR)/$$b"; \
	done

clean:
	$(CARGO) clean

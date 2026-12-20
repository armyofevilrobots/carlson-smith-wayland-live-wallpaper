CARGO := cargo

.PHONY: all release test screenshots clean

all: release test screenshots

release:
	$(CARGO) build --release

test:
	$(CARGO) test --release

# Regenerates media/animated.gif and every media/screen-<theme>.png
# (requires the release build of the render examples).
screenshots: release
	python3 tools/gen_media.py

clean:
	$(CARGO) clean

.PHONY: app installer

app:
	./packaging/build.sh app

installer:
	./packaging/build.sh installer

PREFIX := env_var_or_default('PREFIX', '/usr/local')
DESTDIR := env_var_or_default('DESTDIR', '')
BINDIR := PREFIX / 'bin'
DATADIR := PREFIX / 'share'
APPID := 'io.github.alyraffauf.Switchyard'

# Show available recipes
default:
    @just --list

# Install development dependencies
install-deps:
    sudo dnf install cargo rust clippy rustfmt gtk4-devel glib2-devel gobject-introspection-devel libadwaita-devel just

# Install Flatpak dependencies
install-flatpak-deps:
    flatpak install flathub org.gnome.Platform//51 org.gnome.Sdk//51 org.freedesktop.Sdk.Extension.rust-stable//26.08

# Build the application
build:
    cargo build --release --locked
    cp "${CARGO_TARGET_DIR:-target}/release/switchyard" switchyard

# Build the terminal picker without GTK
build-sw:
    cargo build --release --locked -p sw
    cp "${CARGO_TARGET_DIR:-target}/release/sw" sw

# Build the native macOS application bundle and zip archive
macos:
    macos/build.sh

# Install to system
install: build
    install -Dm755 switchyard {{quote(DESTDIR + BINDIR + '/switchyard')}}
    install -Dm644 data/{{APPID}}.desktop {{quote(DESTDIR + DATADIR + '/applications/' + APPID + '.desktop')}}
    install -Dm644 data/{{APPID}}.metainfo.xml {{quote(DESTDIR + DATADIR + '/metainfo/' + APPID + '.metainfo.xml')}}
    install -Dm644 data/icons/hicolor/scalable/apps/{{APPID}}.svg {{quote(DESTDIR + DATADIR + '/icons/hicolor/scalable/apps/' + APPID + '.svg')}}

# Uninstall from system
uninstall:
    rm -f {{quote(DESTDIR + BINDIR + '/switchyard')}}
    rm -f {{quote(DESTDIR + DATADIR + '/applications/' + APPID + '.desktop')}}
    rm -f {{quote(DESTDIR + DATADIR + '/metainfo/' + APPID + '.metainfo.xml')}}
    rm -f {{quote(DESTDIR + DATADIR + '/icons/hicolor/scalable/apps/' + APPID + '.svg')}}

# Clean build artifacts
clean:
    cargo clean
    rm -f switchyard sw

# Update the bundled AdGuard tracking-parameter filter list
update-adguard:
    curl -fsSL https://raw.githubusercontent.com/AdguardTeam/AdGuardFilters/master/TrackParamFilter/sections/general_url.txt -o crates/switchyard-routing/data/adguard_filter.txt
    @echo "Updated crates/switchyard-routing/data/adguard_filter.txt"

# Set as default browser
set-default:
    xdg-mime default {{APPID}}.desktop x-scheme-handler/http
    xdg-mime default {{APPID}}.desktop x-scheme-handler/https
    @echo "Switchyard is now your default browser"

# Update Rust dependencies and Flatpak sources
update-rust-deps:
    cargo update
    scripts/generate-flatpak-cargo-sources.py

# Check formatting and lint every workspace target
lint:
    cargo fmt --all --check
    cargo clippy --workspace --locked --all-targets -- -D warnings -D clippy::pedantic

# Run unit tests
test:
    cargo test --workspace --locked

# Run property tests with expanded case coverage
proptest cases='2048':
    #!/usr/bin/env bash
    set -euo pipefail
    crates=(switchyard-routing switchyard-core switchyard-app switchyard-platform sw)
    for crate in "${crates[@]}"; do
        count="$(cargo test --locked -p "$crate" proptests -- --list | grep -c ': test$' || true)"
        if [ "$count" -eq 0 ]; then
            echo "error: expected property tests in ${crate}, found 0" >&2
            exit 1
        fi
    done
    PROPTEST_CASES="{{cases}}" cargo test --locked \
        -p switchyard-routing \
        -p switchyard-core \
        -p switchyard-app \
        -p switchyard-platform \
        -p sw \
        proptests

# Run tests with coverage report
test-coverage:
    @echo "Running tests with coverage..."
    cargo llvm-cov --workspace --locked --lcov --output-path target/coverage.lcov

# Build and install Flatpak (development version)
flatpak:
    [ -f build-repo/config ] || rm -rf build-repo
    flatpak run org.flatpak.Builder --user --install --force-clean --repo=build-repo build-dir flatpak/{{APPID}}.Devel.yml

# Build Flatpak and export a .flatpak bundle for distribution
flatpak-bundle: flatpak
    flatpak build-bundle build-repo switchyard.flatpak {{APPID}}.Devel

# Build the browser extension (TypeScript + React)
build-extension:
    cd webextension && npm ci && npm run build

# Package the already-built extension as a Firefox-targeted directory
package-extension-firefox:
    #!/usr/bin/env bash
    set -euo pipefail
    root="{{justfile_directory()}}"
    extdir="${root}/webextension"
    outdir="${root}/firefox-extension"

    rm -rf "${outdir}"
    mkdir -p "${outdir}"
    cp -R "${extdir}/build" "${extdir}/icons" "${extdir}/popup.html" "${outdir}/"
    rm -f "${outdir}/build/manifest.firefox.json"
    cp "${extdir}/manifest.firefox.json" "${outdir}/manifest.json"
    echo "Extension packaged: firefox-extension/"

# Package the already-built extension as a Chrome-targeted zip archive
package-extension-chrome:
    #!/usr/bin/env bash
    set -euo pipefail
    root="{{justfile_directory()}}"
    extdir="${root}/webextension"
    outfile="${root}/switchyard-webextension-chrome.zip"
    staging="$(mktemp -d)"
    trap 'rm -rf "${staging}"' EXIT

    rm -f "${outfile}"
    cp -R "${extdir}/build" "${extdir}/icons" "${extdir}/popup.html" "${staging}/"
    jq 'del(.key)' "${extdir}/manifest.json" > "${staging}/manifest.json"
    cd "${staging}" && zip -r "${outfile}" .
    echo "Extension bundled: switchyard-webextension-chrome.zip"

# Build the extension once and package it for both Firefox and Chrome
bundle-extension: build-extension package-extension-firefox package-extension-chrome

# Cut a new release: bump version, commit, tag, and push master + tag
release version:
    #!/usr/bin/env bash
    set -euo pipefail
    version="{{version}}"
    tag="v${version}"
    metainfo="data/{{APPID}}.metainfo.xml"
    manifest="webextension/manifest.json"
    firefox_manifest="webextension/manifest.firefox.json"
    pkgjson="webextension/package.json"
    pkglock="webextension/package-lock.json"

    if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]]; then
        echo "error: '$version' is not valid semver (expected X.Y.Z)" >&2
        exit 1
    fi

    branch="$(git symbolic-ref --short HEAD)"
    if [ "$branch" != "master" ]; then
        echo "error: must be on master (currently on $branch)" >&2
        exit 1
    fi

    dirty="$(git status --porcelain -- ':!Cargo.toml' ':!Cargo.lock' ":!${metainfo}" ":!${manifest}" ":!${firefox_manifest}" ":!${pkgjson}" ":!${pkglock}")"
    if [ -n "$dirty" ]; then
        echo "error: working tree has changes outside Cargo.toml, Cargo.lock, ${metainfo}, ${manifest}, ${firefox_manifest}, ${pkgjson}, ${pkglock}:" >&2
        echo "$dirty" >&2
        exit 1
    fi

    if git rev-parse --verify --quiet "refs/tags/${tag}" >/dev/null; then
        echo "error: tag ${tag} already exists" >&2
        exit 1
    fi

    if ! grep -q "<release version=\"${version}\"" "${metainfo}"; then
        echo "error: ${metainfo} has no <release version=\"${version}\"> entry" >&2
        echo "       add a release entry with notes before running 'just release'" >&2
        exit 1
    fi

    just test
    just proptest

    sed -i -E "s/^version = .*/version = \"${version}\"/" Cargo.toml
    cargo update --offline --workspace

    sed -i -E 's/^(\s*"version"\s*:\s*)"[^"]+"/\1"'"${version}"'"/' "${manifest}"
    if ! grep -qE '"version"\s*:\s*"'"${version}"'"' "${manifest}"; then
        echo "error: failed to update version in ${manifest}" >&2
        exit 1
    fi

    sed -i -E 's/^(\s*"version"\s*:\s*)"[^"]+"/\1"'"${version}"'"/' "${firefox_manifest}"
    if ! grep -qE '"version"\s*:\s*"'"${version}"'"' "${firefox_manifest}"; then
        echo "error: failed to update version in ${firefox_manifest}" >&2
        exit 1
    fi

    (cd webextension && npm version --no-git-tag-version --ignore-scripts --allow-same-version "${version}")

    git add Cargo.toml Cargo.lock "${metainfo}" "${manifest}" "${firefox_manifest}" "${pkgjson}" "${pkglock}"
    git commit -m "update for ${tag}"
    git tag -a "${tag}" -m "${tag}"
    git push origin master
    git push origin "${tag}"

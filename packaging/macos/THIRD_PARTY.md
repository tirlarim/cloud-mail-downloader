# Included components

The application includes aria2 1.37.0, copyright 2006–2019 Tatsuhiro Tsujikawa and other aria2 contributors, under GNU GPL version 2 or later with the exceptions in its COPYING file. The complete unmodified source archive is included beside this document. Its SHA-256 is `60a420ad7085eb616cb6e2bdf0a7206d68ff3d37fb5a956dc44242eb2f79b66b`.

The included `build-aria2.sh` is the build recipe from `packaging/macos/` in the application's source repository. It builds generic arm64 and x86_64 binaries for macOS 12.7 or newer, combines them with lipo, and uses system AppleTLS, libxml2, zlib and C++ libraries. Homebrew libraries are not linked. BitTorrent, SSH, OpenSSL, SQLite, gettext and c-ares are disabled.

The bundled wslay sources and their MIT license are in the aria2 source archive. aria2 and wslay licenses are also available in the application's Resources/Licenses directory. Notices for the Rust and JavaScript dependencies are in Resources/THIRD-PARTY-NOTICES.txt.

Official aria2 source: https://github.com/aria2/aria2/releases/tag/release-1.37.0

The application also includes the Sparkle 2 framework for macOS software updates. Its license and third-party notices are bundled in Resources/Licenses/Sparkle-LICENSE.

Official Sparkle releases: https://github.com/sparkle-project/Sparkle/releases

# Formula of the tap iodnoorov/homebrew-tap (Formula/ymusic.rb there): the release binaries.
# On a release: the version in the four URLs, then the sha256 of each archive from its .sha256 file.
class Ymusic < Formula
  desc "Terminal client for Yandex Music"
  homepage "https://github.com/iodnoorov/ymusic"
  license all_of: ["MIT", "FDK-AAC"]

  on_macos do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.15.0/ymusic-3.15.0-aarch64-macos.tar.gz"
      sha256 "1dcd5721fba5cc967233b5927240b8421ae17b60f1047b14b837cb7f101c6870"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.15.0/ymusic-3.15.0-x86_64-macos.tar.gz"
      sha256 "1b58a6a08fdfef2c5937df22bc7c00abb463fb2e679fcbbdbab9acc3db1c92bd"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.15.0/ymusic-3.15.0-aarch64-linux.tar.gz"
      sha256 "a881519dcbb55cae8559a531a1f26cb32826d587dc3c41b2d4c707d50dce8134"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.15.0/ymusic-3.15.0-x86_64-linux.tar.gz"
      sha256 "ab730038a1f8c9b812224ec8811ab4b570db436180ca8553027b3dd8dec43e1f"
    end
  end

  def install
    bin.install "ymusic"
    doc.install "README.md"
    prefix.install "LICENSE", "LICENSE-FDK-AAC"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/ymusic --version")
  end
end

# Formula of the tap iodnoorov/homebrew-tap (Formula/ymusic.rb there): the release binaries.
# On a release: the version in the four URLs, then the sha256 of each archive from its .sha256 file.
class Ymusic < Formula
  desc "Terminal client for Yandex Music"
  homepage "https://github.com/iodnoorov/ymusic"
  license all_of: ["MIT", "FDK-AAC"]

  on_macos do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.17.0/ymusic-3.17.0-aarch64-macos.tar.gz"
      sha256 "09cb94ef71b598d575a1c20dd6441e18a1f35970c6ba72a5207b2a0d01d3e7d4"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.17.0/ymusic-3.17.0-x86_64-macos.tar.gz"
      sha256 "dc61476c8ba551e6c7cb63b67fa873ca33b44a8412e2d17fe43548120da65dd9"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.17.0/ymusic-3.17.0-aarch64-linux.tar.gz"
      sha256 "4aa8de4837f2210992b0ba2aeb073df8b2be02d9fb9ba823b8cecc94dbedc265"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.17.0/ymusic-3.17.0-x86_64-linux.tar.gz"
      sha256 "5b558b921cf79e4f84facbd133d1dfadea34bcac92aadb35fdb4ce7ee327e5cd"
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

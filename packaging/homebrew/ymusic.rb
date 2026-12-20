# Formula of the tap iodnoorov/homebrew-tap (Formula/ymusic.rb there): the release binaries.
# On a release: the version in the four URLs, then the sha256 of each archive from its .sha256 file.
class Ymusic < Formula
  desc "Terminal client for Yandex Music"
  homepage "https://github.com/iodnoorov/ymusic"
  license all_of: ["MIT", "FDK-AAC"]

  on_macos do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.18.0/ymusic-3.18.0-aarch64-macos.tar.gz"
      sha256 "dc0e5a85293cb7efff78c779573baf07e9086216cd7517bf0aef665034cf2cd3"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.18.0/ymusic-3.18.0-x86_64-macos.tar.gz"
      sha256 "d7f7d48f0611697bd1fe37ff6dd4f96f7a2d7d396330f4bcd3bd1396a7b6c8e1"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.18.0/ymusic-3.18.0-aarch64-linux.tar.gz"
      sha256 "0ed8de351ed2a56eb6d1ed74ac852abf57781f8b83650f552465428e6b500695"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.18.0/ymusic-3.18.0-x86_64-linux.tar.gz"
      sha256 "019ee553dbe639f2870d3f402651b324c98a9b3e6a9565bd475af07eec04b8dc"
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

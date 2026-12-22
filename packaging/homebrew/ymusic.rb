# Formula of the tap iodnoorov/homebrew-tap (Formula/ymusic.rb there): the release binaries.
# On a release: the version in the four URLs, then the sha256 of each archive from its .sha256 file.
class Ymusic < Formula
  desc "Terminal client for Yandex Music"
  homepage "https://github.com/iodnoorov/ymusic"
  license all_of: ["MIT", "FDK-AAC"]

  on_macos do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.19.1/ymusic-3.19.1-aarch64-macos.tar.gz"
      sha256 "9cb0a9aac1691057371f60183b0dc09bf980bbdf5774512268d95f3527eaff77"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.19.1/ymusic-3.19.1-x86_64-macos.tar.gz"
      sha256 "63468e70191d652615fae2b88cc8416390607ba1eefec0aeb99d654df83cb8ad"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.19.1/ymusic-3.19.1-aarch64-linux.tar.gz"
      sha256 "cf3106f6a601c75d9a2bcda0edacb834eeff8720ff5f2cdcbb42f515d29b36da"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.19.1/ymusic-3.19.1-x86_64-linux.tar.gz"
      sha256 "021cde33914f330449fe21e4e4441e561bb23645d7def3af093f6a149b8714db"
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

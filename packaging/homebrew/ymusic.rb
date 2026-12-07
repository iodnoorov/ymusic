# Formula of the tap iodnoorov/homebrew-tap (Formula/ymusic.rb there): the release binaries.
# On a release: the version in the four URLs, then the sha256 of each archive from its .sha256 file.
class Ymusic < Formula
  desc "Terminal client for Yandex Music"
  homepage "https://github.com/iodnoorov/ymusic"
  license all_of: ["MIT", "FDK-AAC"]

  on_macos do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.16.0/ymusic-3.16.0-aarch64-macos.tar.gz"
      sha256 "cab1c82ac6be042abb33e009359aaa291a99e6f7d4a896b88347064d99c7dc15"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.16.0/ymusic-3.16.0-x86_64-macos.tar.gz"
      sha256 "65fc73ada9e883af4fbb9af2d2784826e10bdce308251efe372e9ea4c80b08e5"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.16.0/ymusic-3.16.0-aarch64-linux.tar.gz"
      sha256 "8edc4ed34836cb408e2fbe406cb9258171c0bbab4018efcbd77403bdf31feae0"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.16.0/ymusic-3.16.0-x86_64-linux.tar.gz"
      sha256 "644f5f541db2410fd731cebf5f8fbeeb23da27e244d00841c3cd1a31686ef187"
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

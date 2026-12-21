# Formula of the tap iodnoorov/homebrew-tap (Formula/ymusic.rb there): the release binaries.
# On a release: the version in the four URLs, then the sha256 of each archive from its .sha256 file.
class Ymusic < Formula
  desc "Terminal client for Yandex Music"
  homepage "https://github.com/iodnoorov/ymusic"
  license all_of: ["MIT", "FDK-AAC"]

  on_macos do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.19.0/ymusic-3.19.0-aarch64-macos.tar.gz"
      sha256 "ad11c1c2b09348e7d00d886c9d9e6dc1d885943bbb53a006d804705ec36fcf07"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.19.0/ymusic-3.19.0-x86_64-macos.tar.gz"
      sha256 "f8ff1765d5254301b9af3f7f7df64a013042f26b249ed63be5db2173bf1f02ee"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.19.0/ymusic-3.19.0-aarch64-linux.tar.gz"
      sha256 "3ac24dd126c83c8b98329e6ae5881fc8148f7ac7118276043e2d92d9d054d26f"
    end
    on_intel do
      url "https://github.com/iodnoorov/ymusic/releases/download/v3.19.0/ymusic-3.19.0-x86_64-linux.tar.gz"
      sha256 "18cf585023456beebac8c96d43398954406fa0b6195c368630bc8e20463273f9"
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

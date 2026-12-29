class Nereus < Formula
  desc "Terminal-First AI Programming Mentor Built in Rust"
  homepage "https://nereuslabs.github.io/landing/"
  version "0.3.0"
  license "MIT"

  on_macos do
    depends_on arch: :arm64
    url "https://github.com/nereuslabs/nereus/releases/download/v0.3.0/nereus-v0.3.0-darwin-arm64.tar.gz"
    sha256 "73dda425c81e5501c899ebed9974875d529f77dfe80e77601e0dd4e559defc62"
  end

  on_linux do
    depends_on arch: :x86_64
    url "https://github.com/nereuslabs/nereus/releases/download/v0.3.0/nereus-v0.3.0-linux-x64.tar.gz"
    sha256 "2806001de2d86c11ebfecdbb9b9a92d2fb98448a24d43d00f74178f067cc3c11"
  end

  def install
    bin.install "nereus"
  end

  test do
    assert_equal "nereus #{version}", shell_output("#{bin}/nereus --version").strip
  end
end

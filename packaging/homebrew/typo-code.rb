class TypoCode < Formula
  desc "Fast, standalone Rust coding-agent harness (Pi 1.0.0 compatible)"
  homepage "https://github.com/TheFreeIntelligenceCompany/typo"
  version "0.1.3"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.3/typo-0.1.3-aarch64-apple-darwin.tar.gz"
      sha256 "7ce5b67703674d4d70ab808f64934556f3a5109d511932914401cdf5793d6deb"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.3/typo-0.1.3-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "3bb57752b85939a67dc261c999291b36acc68394e8e5207e39c3dc6eb9be74d0"
    end
    on_intel do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.3/typo-0.1.3-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "565aa056f26d3d782b5c812caf9aa870d318a2b78f7c3b16ec190fd695659798"
    end
  end

  def install
    libexec.install Dir["*"]
    bin.install_symlink libexec/"bin/typo"
  end

  test do
    assert_equal version.to_s, shell_output("#{bin}/typo --version").strip
  end
end

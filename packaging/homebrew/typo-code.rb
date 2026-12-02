class TypoCode < Formula
  desc "Fast, standalone Rust coding-agent harness (Pi 1.0.0 compatible)"
  homepage "https://github.com/TheFreeIntelligenceCompany/typo"
  version "0.1.2"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.2/typo-0.1.2-aarch64-apple-darwin.tar.gz"
      sha256 "5d411e08db72d121c4a8bfa0778f2b0b74a77254d95ddb24cd22b022b9940b03"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.2/typo-0.1.2-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "78977807fc82af5a2bab392a13a594cd9f03a0a8d018ba9f97ca915743ad0349"
    end
    on_intel do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.2/typo-0.1.2-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "e02deb51762d6c2d8d2331231bf4427debedb7f8bbb8ee7d283da4533dc8edf3"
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

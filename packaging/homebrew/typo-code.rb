class TypoCode < Formula
  desc "Fast, standalone Rust coding-agent harness (Pi 1.0.0 compatible)"
  homepage "https://github.com/TheFreeIntelligenceCompany/typo"
  version "0.1.1"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.1/typo-0.1.1-aarch64-apple-darwin.tar.gz"
      sha256 "76aad011f75582d3834b221f0f9cfd8faaaea5520a7c6c4f2023c78b750a661f"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.1/typo-0.1.1-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "ff72c28efde980980208f694759b058c07c622decb847ef875cf34a9720ec075"
    end
    on_intel do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.1/typo-0.1.1-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "3a9170f4163b0c1d254d11e4ad0b25f847a31b4ed9dc9fbf4b6b603c6d94f4c4"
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

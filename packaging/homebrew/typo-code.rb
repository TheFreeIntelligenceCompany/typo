# Template Homebrew formula for `TheFreeIntelligenceCompany/homebrew-tap`.
#
# During a tagged release (`v*`), `.github/workflows/distribution.yml` runs
# `scripts/render_homebrew_formula.py --manifest dist/manifest.json --out dist/typo-code.rb`
# to generate the exact versioned formula with verified SHA-256 digests and
# optionally pushes it to `TheFreeIntelligenceCompany/homebrew-tap` when
# `HOMEBREW_TAP_TOKEN` is configured.
#
# Users install via:
#   brew install TheFreeIntelligenceCompany/tap/typo-code

class TypoCode < Formula
  desc "Fast, standalone Rust coding-agent harness (Pi 1.0.0 compatible)"
  homepage "https://github.com/TheFreeIntelligenceCompany/typo"
  version "0.1.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.0/typo-0.1.0-aarch64-apple-darwin.tar.gz"
      sha256 "REPLACE_WITH_SHA256_FROM_RELEASE"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.0/typo-0.1.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "REPLACE_WITH_SHA256_FROM_RELEASE"
    end
    on_intel do
      url "https://github.com/TheFreeIntelligenceCompany/typo/releases/download/v0.1.0/typo-0.1.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "REPLACE_WITH_SHA256_FROM_RELEASE"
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

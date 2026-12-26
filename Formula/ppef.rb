# The `ppef` command for Homebrew. `cargo xtask tap` rewrites the version and checksums after each release.
class Ppef < Formula
  desc "Claim-driven, deterministic evaluation framework for experiments"
  homepage "https://github.com/Mearman/PPEF"
  version "3.0.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/Mearman/PPEF/releases/download/v#{version}/ppef-#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "bd18d1799b5b56f067236192e5dfedfe3ea52b56163cd50c3a8d76f67ac94279"
    end
    on_intel do
      url "https://github.com/Mearman/PPEF/releases/download/v#{version}/ppef-#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "7bf5d183c5e5dd92fe170da09bdbf861a1e98c89a7583537ede6c5fa994c2d50"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/Mearman/PPEF/releases/download/v#{version}/ppef-#{version}-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "71ba1a47ff993fef29c58a069abdebfe5ffa7e1671b30dab35f0284b647e0b43"
    end
    on_intel do
      url "https://github.com/Mearman/PPEF/releases/download/v#{version}/ppef-#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "7778a9d065f0f0ade3472859cd270c66900960057444d62a6ec4619dac431ce5"
    end
  end

  def install
    bin.install "ppef"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/ppef --version")
  end
end

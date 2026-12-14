import { readFileSync } from 'node:fs';
import { versionParts } from './release-notes';

export function renderFormula(version: string, sums: string): string {
  versionParts(version);
  const release = `https://github.com/waveos-industries/waveos/releases/download/v${version}`;
  const download = (target: string, indent: string) => {
    const archive = `waveos-v${version}-${target}.tar.gz`;
    const sha256 = sums
      .split('\n')
      .map(line => line.split('  '))
      .find(([, name]) => name === archive)?.[0];
    if (!sha256 || !/^[a-f0-9]{64}$/.test(sha256))
      throw new Error(`SHA256SUMS has no valid checksum for ${archive}.`);
    return `${indent}url "${release}/${archive}"\n${indent}sha256 "${sha256}"`;
  };
  return `class Waveos < Formula
  desc "Local-first control plane for AI coding agents"
  homepage "https://github.com/waveos-industries/waveos"
${download('aarch64-apple-darwin', '  ')}
  license "MIT"

  on_macos do
    depends_on arch: :arm64
  end

  on_linux do
    depends_on arch: :x86_64

    on_intel do
${download('x86_64-unknown-linux-gnu', '      ')}
    end
  end

  def install
    bin.install "wave", "wave-daemon"
  end

  test do
    assert_equal "wave #{version}", shell_output("#{bin}/wave --version").strip
    assert_equal "wave-daemon #{version}", shell_output("#{bin}/wave-daemon --version").strip
  end
end
`;
}

if (import.meta.main) {
  try {
    const [version, path] = process.argv.slice(2);
    if (!version || !path) throw new Error('Usage: homebrew.ts VERSION SHA256SUMS.txt');
    process.stdout.write(renderFormula(version, readFileSync(path, 'utf8')));
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}

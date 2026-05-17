# Maintainer: yourname <youremail@example.com>
pkgname=rorocode
pkgver=0.1.0
pkgrel=1
pkgdesc="Multi-agent AI terminal orchestration tool — mix Gemini, OpenAI, Claude, DeepSeek and more in one team"
arch=('x86_64' 'aarch64')
url="https://github.com/yourusername/rorocode"
license=('MIT')
depends=('gcc-libs')
makedepends=('rust' 'cargo')
source=("$pkgname-$pkgver.tar.gz::$url/archive/v$pkgver.tar.gz")
sha256sums=('SKIP')   # fill in after publishing

build() {
    cd "$pkgname-$pkgver"
    cargo build --release --locked
}

package() {
    cd "$pkgname-$pkgver"
    install -Dm755 "target/release/$pkgname" "$pkgdir/usr/bin/$pkgname"
    install -Dm644 README.md "$pkgdir/usr/share/doc/$pkgname/README.md"
}

# Arch Linux package

`PKGBUILD` builds `nirikara-git` from the repository's main branch.

paru can install it straight from GitHub. Add this to `/etc/paru.conf`:

```ini
[nirikara]
Url = https://github.com/davinov/nirikara
Path = contrib/arch
```

Then `paru -Sy --pkgbuilds`, and `paru -S nirikara-git`. Update with `paru -Syu --devel`.

Or build and install it from a clone:

```sh
cd contrib/arch
makepkg -si
```

The CI job in `.github/workflows/arch.yml` builds it in an Arch container on each
push that touches the build, and checks it with namcap.

## Publish to the AUR

Once, with an AUR account and its SSH key:

```sh
git clone ssh://aur@aur.archlinux.org/nirikara-git.git aur
```

Then, each time the PKGBUILD changes (not for each commit: a -git package
updates its version when users build it):

```sh
cp PKGBUILD nirikara.install aur/
cd aur
makepkg --printsrcinfo > .SRCINFO
git add PKGBUILD nirikara.install .SRCINFO
git commit -m "Update"
git push
```

Keep `.SRCINFO` here in sync too: `makepkg --printsrcinfo > .SRCINFO`.

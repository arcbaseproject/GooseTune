Name: goosetune
Version: 0.1.0
Release: 1%{?dist}
Summary: Linux performance monitoring and governor control
License: MIT
Source0: %{name}-%{version}.tar.gz
BuildRequires: gcc, make, cmake, pkgconf-pkg-config, libX11-devel, pango-devel, cairo-devel
Requires: python3, polkit
%description
A native Goose and MyGoose system performance desktop.
%prep
%autosetup
%build
MYGOOSE_DIR=$PWD/vendor/mygoose make
%install
make DESTDIR=%{buildroot} install
%files
%license LICENSE
/usr/bin/goosetune
/usr/bin/goosetune-profile
/usr/bin/goosetune-settings
/usr/bin/goosetune-device
/usr/bin/goosetune-diagnostics
/usr/libexec/goosetune-helper
/usr/libexec/goosetune_kernel.py
/usr/libexec/goosetune_devices.py
/usr/share/polkit-1/actions/org.goosetune.governors.policy
/usr/share/applications/goosetune.desktop
/usr/share/icons/hicolor/scalable/apps/goosetune.svg

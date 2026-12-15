%global debug_package %{nil}
%global _build_id_links none
%global __strip /bin/true

Name:           lb-m5pro-max-driver
Version:        2.1.87
Release:        1%{?dist}
Summary:        Lingbao M5PRO MAX Mouse Driver & Configuration Utility
License:        ISC
URL:            https://github.com/local/lb-m5pro-max-linux
AutoReqProv:    no

%description
Linux port of the Lingbao M5PRO MAX (3151:4026 / 3151:402D) mouse configuration
application, combining the Electron UI with a native Rust USB HID + gRPC-web
backend (iot_driver) and udev rules.

%install
rm -rf %{buildroot}
mkdir -p %{buildroot}/opt/lb-m5pro-max-driver/bin
mkdir -p %{buildroot}/opt/lb-m5pro-max-driver/electron
mkdir -p %{buildroot}/opt/lb-m5pro-max-driver/app
mkdir -p %{buildroot}/usr/bin
mkdir -p %{buildroot}/usr/share/applications
mkdir -p %{buildroot}/usr/share/icons/hicolor/256x256/apps
mkdir -p %{buildroot}/usr/lib/udev/rules.d

cp -a %{_sourcedir}/iot_driver %{buildroot}/opt/lb-m5pro-max-driver/bin/iot_driver
chmod 0755 %{buildroot}/opt/lb-m5pro-max-driver/bin/iot_driver

cp -a %{_sourcedir}/electron/. %{buildroot}/opt/lb-m5pro-max-driver/electron/
cp -a %{_sourcedir}/app/. %{buildroot}/opt/lb-m5pro-max-driver/app/

install -m 0755 %{_sourcedir}/launcher.sh %{buildroot}/opt/lb-m5pro-max-driver/lb-m5pro-max-driver
ln -s /opt/lb-m5pro-max-driver/lb-m5pro-max-driver %{buildroot}/usr/bin/lb-m5pro-max-driver

install -m 0644 %{_sourcedir}/lb-m5pro-max-driver.desktop %{buildroot}/usr/share/applications/lb-m5pro-max-driver.desktop
install -m 0644 %{_sourcedir}/app/company/company_LBM5PROMax/APP.png %{buildroot}/usr/share/icons/hicolor/256x256/apps/lb-m5pro-max-driver.png
install -m 0644 %{_sourcedir}/70-lingbao-m5promax.rules %{buildroot}/usr/lib/udev/rules.d/70-lingbao-m5promax.rules

%post
udevadm control --reload-rules >/dev/null 2>&1 || true
udevadm trigger --subsystem-match=hidraw --subsystem-match=usb >/dev/null 2>&1 || true
update-desktop-database /usr/share/applications >/dev/null 2>&1 || true

%postun
udevadm control --reload-rules >/dev/null 2>&1 || true
update-desktop-database /usr/share/applications >/dev/null 2>&1 || true

%files
/opt/lb-m5pro-max-driver
/usr/bin/lb-m5pro-max-driver
/usr/share/applications/lb-m5pro-max-driver.desktop
/usr/share/icons/hicolor/256x256/apps/lb-m5pro-max-driver.png
/usr/lib/udev/rules.d/70-lingbao-m5promax.rules

#
# spec file for package barelab
#
# Copyright (c) 2026 SUSE LLC
#
# All modifications and additions to the file contributed by third parties
# remain the property of their copyright owners, unless otherwise agreed
# upon. The license for this file, and modifications and additions to the
# file, is the same license as for the pristine package itself (unless the
# license for the pristine package is not an Open Source License, in which
# case the license is the MIT License). An "Open Source License" is a
# license that conforms to the Open Source Definition (Version 1.9)
# published by the Open Source Initiative.

# Please submit bugfixes or comments via https://bugs.opensuse.org/
#

Name:           barelab
Version:        0.1.0
Release:        0
Summary:        TUI for local x86_64 QEMU VMs for bare-metal OS installer testing
License:        GPL-2.0-only
Group:          System/Emulators/PC
URL:            https://github.com/jreidinger/barelab
Source0:        %{name}-%{version}.tar.zst
Source1:        vendor.tar.zst
BuildRequires:  cargo
BuildRequires:  cargo-packaging
BuildRequires:  rust >= 1.75
Requires:       qemu-x86 >= 6.0
Requires:       qemu-tools
Recommends:     qemu-ovmf-x86_64
Suggests:       swtpm
Suggests:       spice-gtk
Suggests:       virt-viewer

# barelab specifically orchestrates x86_64 guests on x86_64 hosts
ExclusiveArch:  x86_64

%description
barelab is a terminal user interface (TUI) written in Rust for managing local
full QEMU virtual machines via QMP sockets and declarative JSON definitions.
It is built specifically as a rapid-iteration testbed for bare-metal OS
installers (such as Agama, YaST, Anaconda) with support for multipath storage
emulation, multi-NIC link toggling, TPM 2.0, UEFI Secure Boot, IPMI BMC,
and hardware watchdogs.

%prep
%autosetup -a1

%build
%{cargo_build}

%install
%{cargo_install}

%files
%doc README.md
%{_bindir}/%{name}

%changelog

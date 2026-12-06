# Omarchy Remote Launchpad

Work with an Omarchy virtual machine or remote machine seamlessly from your Mac (broader support TBC)

![Omarchy Remote Launchpad with a remote ChatGPT window on macOS](screenshot.png)

## Goal

The main goal for this project is to meld an Omarchy machine with your current host. This means using applications installed on Omarchy as if it were native to MacOS or Windows

I want to create the ability to use remote machines and VMs in a way that is indistinguishable from your native applications, allowing you to get the best of both worlds with as little friction as possible

![Demo of Omarchy Remote Launchpad opening Linux apps in native macOS windows](launchpad-demo.gif)

## Limitations

Currently the only supported *client* is OSX with 2 modes of running

- Remote: A preconfigured SSH enabled Omarchy instance (and sufficient access)
- Virtual Machine: An Omarchy instance running locally on your Mac

Start Docker Desktop, then choose **Set up Omarchy** on first launch. If you already have a saved machine, choose **Create VM** in **Manage Machines**. Keep the suggested settings and choose **Create and start VM**. Launchpad prepares the disk, starts Omarchy in the background, installs the bridge agent, and loads your apps without a guest sign-in on first boot. Use **Start VM** to boot a saved virtual machine in the background.

X11 and Xwayland apps open in individual macOS windows. Launchpad gives Google Chrome and Omarchy web apps that use Chrome separate X11 profiles. Omarchy Terminal opens the guest shell in macOS Terminal over SSH. Apps that require native Wayland still need Wayland window streaming.

On a connected VM, choose **Install apps…** to open Omarchy Terminal. After installing an app with a desktop launcher, return to Launchpad and choose **Refresh**.

You can supply a guest password for later sign-ins and `sudo`. If you leave it blank, Launchpad generates one and saves it in the owner-only file `~/Library/Application Support/omarchy-launchpad/VMs/<workspace-id>/shell/guest-password`.

In **Manage Machines**, **Remove** stops the selected VM and deletes its disk files. If that VM was active, it also clears the current selection.

## On the Horizon

- Windows Support
- File Shares
- Audio / Video streaming
- Broader Window Manager (Wayland)

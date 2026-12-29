---
title: The admin console
lead: Admin is the app for the people who run the organisation. This page says who sees it, how to open it and what each of its areas is for.
---

## Who sees Admin

| Role | What they see |
| --- | --- |
| **Owner** | Every area. Only an Owner gives and takes roles, and only an Owner disables or offboards an Owner |
| **Admin** | Every area |
| **Auditor** | **Audit** only, with its export and its check |
| **Member** | Nothing. Admin says that it is for those who run the organisation |

The foot of Admin's sidebar shows your role.

An organisation must keep at least one Owner. The server refuses to remove the last one.

> [!TIP]
> Give the Owner role to two people. If one loses all their devices, the other can help them to recover.

## Open Admin

- **On the Mac:** choose **Go**, then your organisation, then **Admin**. The shortcut is <kbd>⌘6</kbd>. Admin opens in a window of its own.
- **On the iPad:** Admin is the sixth app in the app switcher. The shortcut is <kbd>⌘6</kbd>.
- **On the iPhone:** tap the shield button at the top of **Home**. The button shows a number when something waits for you.

![Admin on the iPhone, with its areas: People, Devices, Spaces, Policies, Mail Domains, Audit, Emergency Access and Health.](iphone-admin.png "Admin on the iPhone")

## The areas

| Area | What you do there |
| --- | --- |
| **Getting Started** | The first steps of a new organisation |
| [**People**](/docs/administering/people-and-devices/) | Invite people, give roles and mail addresses, put people in groups, make shared mailboxes, offboard |
| [**Devices**](/docs/administering/people-and-devices/#devices) | Approve and revoke devices |
| [**Spaces**](/docs/administering/spaces/) | Make spaces, name their Managers, archive |
| [**Policies**](/docs/administering/policies/) | The rules of the organisation |
| [**Mail Domains**](/docs/administering/mail-domains/) | The domains that your mail addresses use |
| [**Audit**](/docs/administering/audit/) | The record of what was done |
| [**Emergency Access**](/docs/administering/emergency-access/) | Read a space that you have no access to, for a set time |
| [**Health**](/docs/administering/health/) | The server's version, jobs, backups and storage |

A number beside an area shows what waits there: devices that wait for approval, requests for emergency access, mail domains with a wrong record, and Health cards that need a look.

Admin reads an area when you open it, and again after each thing that you do. To read it again now, click **Refresh** on the Mac, or pull down on the iPhone and the iPad.

## Getting Started

A new organisation's Owners and Admins see **Getting Started** first. It lists seven steps and ticks each one when it is done.

| Step | It is done when |
| --- | --- |
| Your server is running | Always |
| You joined as an Owner | Always |
| Choose where backups go | A schedule is set, and one good backup exists |
| Add your phone | You have an iPhone or an iPad in the organisation |
| Invite your team | The organisation has more than one person |
| Send and receive mail outside the org | A mail domain is verified |
| Look over the policies | A policy was changed |

Each step has a button that takes you to the place where you do it.

When you do not need the list, click **Hide This List**. The list is then hidden for everyone who runs the organisation, and it does not come back.

## What Admin cannot see

Owners and Admins run the organisation, but they do not read everything in it. Admin shows the name, the size and the activity of each space, not what is in the space.

To read a space that you have no access to, you ask for [emergency access](/docs/administering/emergency-access/). The request is recorded, and the people of the space are told.

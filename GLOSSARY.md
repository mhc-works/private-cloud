# Private Cloud

A personal, data-saving Superapp on the Raspberry Pi: a Core with one database and one interface that brings the areas of a household's life together and connects existing services.

Conversation, data model and code use the same terms. Do not translate them, not even in a German conversation. Only the texts of the German interface use German words (`docs/design.md`).

## Language

### Structure

**Core**:
The own server as the sum of the Core Services (identity, Sync, search, LLM access, the one database). The Modules connect to it but are not part of it.
_Avoid_: Kernel, Backend, Platform, Hub

**Timeline**:
A Core Service that merges time-related entries of all Modules by time (e.g. Journal Entries, photos, places, Tasks). Each Module declares in its Manifest what it contributes.
_Avoid_: Feed, Chronicle

**Core Service**:
A part of the Core that all Modules need, e.g. identity, global and Module settings, push notifications, Sync and Conflicts.
_Avoid_: Base Service

**Module**:
An area of life with its own schema, its own role and a Manifest, built on the Core Services (e.g. notes, contacts, calendar, News).
_Avoid_: Plugin, App, Feature, Light Domain

**Manifest**:
The binding declaration of a Module: which schema and role it has, which Data Classes it touches, which Module Permissions it requests and which Approved Outflows it needs.
_Avoid_: Contract, Config

**Connector**:
A Module that connects an External Service. The truth of its data lies with the External Service, not in the Core.
_Avoid_: Bridge, Adapter, Integration, Heavy Service

**External Service**:
An existing application that keeps running on its own and is connected through a Connector, because rebuilding it is unrealistic (e.g. Home Assistant, Immich).
_Avoid_: Third-Party Service, Third-Party App, Heavy Service

**Building Block**:
A finished open source component that runs as part of the Core, holds no truth of its own and is replaceable (e.g. the REST layer in front of the database).
_Avoid_: Middleware, Dependency

### Data and Protection

**Data Class**:
The classification of data by where it may flow. It determines the LLM routing and whether an Item can be Encrypted. There are exactly two: Vault and Common Data.
_Avoid_: Category, Sensitivity

**Vault**:
The Data Class of all personal and individual data of a User. It leaves the house only through an Approved Outflow, and reaches a remote LLM only anonymized and only at a provider bound by the GDPR. Only Vault Items can be Encrypted.
_Avoid_: Safe, private, secret, sensitive

**Common Data**:
The Data Class of global objects without relation to a User, which all Users share (e.g. Foods, News articles). References run only from Vault to Common Data, never the other way; who uses it stays hidden. Whoever creates or changes it is named on the Revision, unless they choose anonymous. If it has Owners, the server can read Owners and Shares; that hides it from other Users, not from the Admin.
_Avoid_: public, Master Data

**Owner**:
A User to whom an Item belongs. Only Owners may delete it permanently and appoint or remove Owners. Every Vault Item has one or more equal Owners; for Common Data they are optional (e.g. a Book). Without an Owner, all maintain it together.
_Avoid_: Proprietor, private, public

**Encrypted**:
A Vault Item whose content only the devices of its User can read, because the User encrypted it with a separate password. The server knows neither title nor content; there is no server search, merging or Share for it. A User can create single Items or all new Items of a Module this way. Common Data is never Encrypted.
_Avoid_: Sealed, Locked, private, Safe, E2EE

**Approved Outflow**:
A data flow out of the house, declared in the Manifest and approved by the User: to a remote LLM for a concrete purpose (e.g. recognizing a photo of a meal) or to an External Service outside the own network. A flow to an External Service in the house is none; it only appears in the Manifest. The User always sees which ones are active and what went out last.
_Avoid_: Approved Use Case, Data Leak, Exception, Opt-in

**Anonymized Call**:
An LLM call from which everything that points to the User (metadata, names, places, time) is removed before sending. The constant API key counts as an accepted residual risk.
_Avoid_: pseudonymous, masked

**LLM Gateway**:
The Core Service through which every LLM call runs, local and remote. Only it reaches a remote LLM provider. A call without an Approved Outflow may contain only Common Data. Models on the User's device are exempt, because their data does not leave the device.
_Avoid_: LLM Proxy, AI Service, Router

**Module Permission**:
The permission, granted and revocable by the User, that a Module may read or write data of another Module, modelled on the permissions of Android apps.
_Avoid_: Share, Access Right

**App Password**:
A password for exactly one device and exactly one Module, with which a foreign client works without a Session (e.g. Readest over KOSync). It can be revoked at any time.
_Avoid_: Device Password, Token

**Session**:
The time between sign-in and sign-out of a User on one device. The sign-in to an External Service is not a Session.
_Avoid_: Login

**Setup**:
The one-time process in which the first User of a fresh Core registers a passkey and becomes Admin. It works only from the home network and only with a Setup Code; afterwards it is locked.
_Avoid_: Onboarding, Registration, Installation

**Setup Code**:
A code that the Core issues only on the Pi and that permits the Setup. It is valid for a short time and for one use.
_Avoid_: Setup Token, PIN, One-Time Password

**Recovery Code**:
A code that the Core issues only on the Pi for a named User, and with which this User registers a new passkey after losing the old one. It is valid for a short time and for one use. Using it ends all previous passkeys and Sessions of the User.
_Avoid_: Reset Token, Reset Code, Backup Code

**Backup**:
An encrypted copy of everything the Core stores, made at one point in time and kept on a USB disk or at an S3 provider. The Core makes it by itself, and the Admin restores it on the Pi. External Services are not part of it.
_Avoid_: Dump, Snapshot, Archive

**Trial Restore**:
The regular test in which the Pi loads the newest Backup into a throw-away database and compares it with what was backed up. The real data stays untouched.
_Avoid_: Restore Test, Dry Run

### People and Product

**Admin**:
Whoever runs the server, installs the Modules and manages the global settings that apply to all Users (e.g. publishers, LLM configuration, token budget). The Admin's interface and the logs never show content of the Users. As operator of the server the Admin can technically access it, and the Superapp tells every User so openly.
_Avoid_: Administrator, Root, Operator

**User**:
A person with an own account.
_Avoid_: Account, Member

**Superapp**:
The one product with a uniform appearance through which a User works with all areas. It exists as Android App and as Web App.
_Avoid_: Frontend, App, Client App

**Android App**:
The native version of the Superapp for Android. Without a network, all Items without heavy content are usable, as well as Files, images and Books marked as available offline.
_Avoid_: Mobile App, Client

**Web App**:
The version of the Superapp for browsers and, as an installed PWA, for the desktop. If the User chose "Remember me" at the sign-in, it works without a network like the Android App.
_Avoid_: Frontend, Desktop App, Web Client

### Items and History

**Item**:
A single entry of a Module (note, list, Task, Recipe), with optional color, icon and Tags. Every Item can be shared on its own.
_Avoid_: Element, Object, Document

**Revision**:
A complete state of an Item at a point in time, with a reference to its predecessors, two of them after a merge. Sync and history use the same Revisions. Each carries author and time, for Common Data anonymous on request. What changed between two Revisions is computed.
_Avoid_: Version, Diff, Snapshot

**Volatile Field**:
A field of an Item without Conflicts, because asking the User would be pointless (e.g. the check mark of a Shopping List entry). The state that the User made last wins, not the one that arrived last; a time in the future counts as the time of the arrival. The Module declares which fields these are.
_Avoid_: Status, Flag

**Attachment**:
An image or file embedded in an Item. It is stored only once and shared by all Revisions that refer to it.
_Avoid_: Blob, Upload

**Trash**:
Where a deleted Item lies with its Revisions until the period set in the Module ends. After that it is permanently gone, with everything that belongs only to it.
_Avoid_: Recycle Bin, Archive

**Conflict**:
Two devices changed the same part of an Item differently, or one deleted what the other edited. All versions are kept until the User decides; changes to different parts are merged without a Conflict. If the Core cannot read or merge the content, the part is the whole Item.
_Avoid_: Sync Error, Collision

**Link**:
A directed reference from one Item to another, also across Modules (e.g. note → Recipe).
_Avoid_: Relation, Connection

**Tag**:
A freely chosen keyword with optional color and icon that Items of all Modules share.
_Avoid_: Label, Category

**Share**:
Sharing an Item with other Users at the level read, edit or manage: singly, through a Tag or through a Folder. A Share through a Tag or Folder can also include Items added in the future.
_Avoid_: Release, Collection, Folder

**Reminder**:
A Task that is bound to another Item, is set and deleted there, and disappears with it. An Item has at most one Reminder.
_Avoid_: Alarm, Notification

**Rich Text**:
The one formatted text that notes, Task descriptions, Recipes and Journal Entries use alike, with text colors, highlighting, links and checkboxes.
_Avoid_: Description, Body, Markdown

### Areas of Life

**Food**:
A normalized foodstuff with name, synonyms and default unit, to which Ingredients, Shopping List entries and later stock and nutrition refer. It is Common Data.
_Avoid_: Ingredient, Product

**Shopping List**:
A list of Foods with quantity and unit. Equal Foods are combined.
_Avoid_: Grocery List

**Checklist**:
A reusable list to tick off (e.g. a packing list) whose check marks stay until the User resets them.
_Avoid_: Todo List, Template

**Task**:
Something to be done by a due date, once or repeatedly, of which the Core reminds persistently.
_Avoid_: Todo

**Recipe**:
Instructions with servings, Ingredients and preparation, modelled on the Nextcloud Cookbook.
_Avoid_: Cookbook Entry

**Ingredient**:
The use of a Food in a Recipe, with quantity, unit, original text and note.
_Avoid_: Food

**Journal Entry**:
A Rich Text for a point in time, optionally with images, mood and place. A day can have several.
_Avoid_: Diary Entry, Daily Note

**Book**:
An e-book in the Module Library, with authors, series, identifiers and one or more files as Attachments. File and metadata are Common Data with an Owner. Reading progress, Bookmarks and Highlights are Vault of the reader; notes about it are notes with a Link to the Book.
_Avoid_: E-Book, Title

**Bookmark**:
A remembered place in a Book, without marked text, optionally with a comment.
_Avoid_: Position, Reading Progress

**Highlight**:
A passage in a Book emphasized in color, optionally with a comment.
_Avoid_: Mark, Annotation, Note

**File**:
A file in the Module Drive, with name, content and Revisions, that lies in exactly one Folder. Unlike an Attachment it stands on its own and is not embedded in another Item.
_Avoid_: Document, Upload

**Folder**:
An Item in the Module Drive that contains Files and further Folders, nested to any depth. A Share on a Folder applies to everything in it, also to what is added later, until a subfolder interrupts the inheritance. Its content belongs to the Owners of the topmost shared Folder. Folders exist only in Drive; other Modules have no containers.
_Avoid_: Directory, Collection

**Trip**:
An Item with a period and destinations that bundles packing lists, notes and Tasks through Links.
_Avoid_: Journey, Vacation

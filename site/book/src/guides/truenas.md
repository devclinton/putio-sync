# Set up on TrueNAS SCALE

**You'll need:** TrueNAS SCALE 24.10 or later with a pool set up for apps, and a Put.io
account.

**You'll end with:** putio-sync running as an app, downloading your Put.io files to a
dataset.

## 1. Make the datasets

Under **Datasets**, create a dataset for downloads, such as `tank/media/putio`. Optionally
create another for a watch folder. The app keeps its own config on an ixVolume unless you
choose otherwise.

The app runs as user and group `568` (`apps`), so give that user write access to these
datasets. Use **Edit Permissions** with **Use ACL Preset: POSIX_APPS**, or choose **Apply
User** with `apps`.

## 2. Install the app

putio-sync isn't in the TrueNAS app catalog yet, so install it as a Custom App:

1. Open **Apps › Discover Apps › Custom App › Install via YAML**.
2. Paste the [Compose file](https://github.com/devclinton/putio-sync/blob/main/packaging/docker-compose/compose.yaml)
   and change:
   - `user` to `"568:568"`.
   - `./downloads` to the path of your downloads dataset, for example
     `/mnt/tank/media/putio`.
   - Optional: `./watch` to a dataset for `.torrent` and `.magnet` files.
   - `./config` to a dataset for the config and state database. Keep it on local storage.
3. Choose **Save** and wait for the app to show **Running**.

The web UI is on port `15432`. To use another port, change the left side of `15432:15432`.

> Once putio-sync is listed in the catalog, you will be able to install it from **Discover
> Apps** by searching for **putio-sync**. Its form uses port `30569` and has storage
> pickers instead of YAML.

## 3. Find the setup code

Open the app from **Apps › Installed**, then choose the logs icon for the putio-sync
container (under **Workloads**). Look for:

```text
  putio-sync needs setting up: no config file
  Open http://localhost:15432/ and enter the setup code:

      ABCD-EFGH-JKLM
```

The `localhost` address in that line is inside the container. Use your TrueNAS address and
port `15432` instead.

## 4. Run the setup wizard

Choose **Web UI** on the app's page, or open `http://<truenas>:15432/`. Then follow
[your first sync](first-sync.md). When it asks for the download folder, enter `/downloads`.

## Keep it updated

When a new release is out, putio-sync shows it on its **What's new** page. A Custom App
doesn't update itself: edit the app, change the image tag (or keep `latest` and redeploy
to pull the new image), then save. Settings and history are kept in the config dataset.

## Next

- Radarr and Sonarr apps need the downloads dataset mounted at the same path. See
  [path mapping](../radarr-and-sonarr.md).
- Metrics are on port `9742` once you publish it in the Compose file (the line is commented
  out) and turn them on in Settings. See [Metrics](../metrics.md).

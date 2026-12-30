# 0017: Prefabs

Status: accepted

## Decision

- A prefab is a file with the extension `.prefab` and the format of scenes. It has one
  object at the top.
- In a scene, an instance of a prefab consists of ordinary objects. Each of them has a
  `PrefabLink`: the prefab, the id of the object there, and the first object of the instance.
  Rendering, physics, scripts and tools do not have to know about prefabs.
- Files store only what is different in an instance: changed values, added and removed
  components, scripts and objects.
- A variant is a prefab whose first object is an instance of another prefab. Prefabs can
  contain instances of others in the same way, to any depth.
- `engine_scene::prefabs` does all of this. `engine_assets` keeps only the text of the files.

## When a prefab changes

`Scene` keeps the prefabs as they were when its objects were made. When a file changes,
`refresh_prefabs`:

1. compares all instances with the old prefabs and keeps only the differences, as for a file,
2. makes the objects again from the new prefabs and the differences,
3. changes only the objects that are not the same now.

Objects keep their ids, so references, the selection and Undo stay correct. Snapshots remember
the prefabs of their time and are updated in the same way when Undo goes back to one.

Objects that were added to a prefab get an id calculated from the instance and their id in the
prefab. It is the same every time, because other files may refer to it. Such ids start at 2^51.

## Differences

- `Changes` compares the JSON data of objects. A path such as
  `components/engine.mesh_renderer/color/r` names a value. Lists and values of scripts are
  compared as a whole.
- References to objects are turned into those of the instance before comparing.
- The name, position and rotation of the first object belong to the instance. They never
  count as differences, and changes of the prefab do not touch them.
- Objects that users add below an instance remember their place among its children.
- The place of the objects of a prefab in the hierarchy cannot be changed in an instance. The
  Hierarchy refuses that. If something else does it, they become ordinary objects.

## In the editor

- `prefab_stage.rs`: a prefab opens instead of the scene, which waits with its unsaved changes
  and Undo steps. Elements of user interfaces are shown on a canvas that is not saved.
  A default light is used if the prefab has none.
- Play goes back to the scene first.
- "Apply" writes the file of the prefab at once. This cannot be undone. If objects were
  added to the prefab this way, the Undo steps of the scene are cleared, because going back
  would add these objects a second time.
- For a variant, "Apply" changes the variant and not the prefab it is based on.
- If the file of a prefab is missing, its instances are shown as one red object. What was
  different is kept in the scene file, and comes back with the prefab.

## Performance

1000 instances with four objects each, in a development build on one cloud core:

| Part | Time |
|---|---|
| Creating them | 44 ms |
| Changing all of them after a change of the prefab | 170 ms |
| Reading the scene | 53 ms |

## Limits

- Creating a prefab from a model copies the objects of the model. New objects in the model
  file do not arrive in the prefab.
- An array, for example the list of materials, is one value. If an instance changes one
  material, it does not follow changes of the others.
- No pictures of prefabs in the Project window.

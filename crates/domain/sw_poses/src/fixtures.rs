//! A made-up arm for the tests of what uses pose sets.

/// The path of the arm in a project.
pub const ARM: &str = "files/models/crane/crane.urdf";

/// A made-up arm: `shoulder` turns about Z up to 90 degrees, `lift` slides 0 to 0.4 m along Z, `elbow` turns about Z without an
/// end, 1 m ahead of the shoulder, `hand` lies 0.5 m ahead of the elbow. `finger` follows the elbow.
pub const ARM_FILE: &str = r#"<robot name="crane">
  <link name="foot"/><link name="upper"/><link name="mast"/><link name="lower"/><link name="hand"/><link name="finger"/>
  <joint name="shoulder" type="revolute">
    <parent link="foot"/><child link="upper"/><axis xyz="0 0 1"/>
    <limit lower="-1.5707963267948966" upper="1.5707963267948966" effort="10" velocity="2"/>
  </joint>
  <joint name="lift" type="prismatic">
    <parent link="upper"/><child link="mast"/><axis xyz="0 0 1"/>
    <limit lower="0" upper="0.4" effort="10" velocity="2"/>
  </joint>
  <joint name="elbow" type="continuous">
    <parent link="mast"/><child link="lower"/><origin xyz="1 0 0"/><axis xyz="0 0 1"/>
  </joint>
  <joint name="wrist" type="fixed">
    <parent link="lower"/><child link="hand"/><origin xyz="0.5 0 0"/>
  </joint>
  <joint name="grip" type="continuous">
    <parent link="hand"/><child link="finger"/><axis xyz="0 0 1"/><mimic joint="elbow" multiplier="-1"/>
  </joint>
</robot>
"#;

/// The arm of [ARM_FILE] with shapes to see: boxes and rods, and a mesh as its hand, `parts/bracket.stl` in millimetres.
pub const SHOWN_ARM_FILE: &str = r#"<robot name="crane">
  <material name="steel"><color rgba="0.55 0.6 0.65 1"/></material>
  <link name="foot">
    <visual><origin xyz="0 0 0.05"/><geometry><box size="0.5 0.5 0.1"/></geometry><material name="steel"/></visual>
  </link>
  <link name="upper">
    <visual><origin xyz="0.5 0 0.2" rpy="0 1.5707963267948966 0"/><geometry><cylinder radius="0.05" length="1"/></geometry></visual>
  </link>
  <link name="mast">
    <visual><origin xyz="1 0 0.2"/><geometry><box size="0.12 0.12 0.4"/></geometry></visual>
  </link>
  <link name="lower">
    <visual><origin xyz="0.25 0 0.4"/><geometry><box size="0.5 0.08 0.08"/></geometry></visual>
  </link>
  <link name="hand">
    <visual>
      <origin xyz="0 0 0.4"/><geometry><mesh filename="parts/bracket.stl" scale="0.005 0.005 0.005"/></geometry>
    </visual>
  </link>
  <link name="finger">
    <visual><origin xyz="0.25 0 0.4"/><geometry><sphere radius="0.04"/></geometry></visual>
  </link>
  <joint name="shoulder" type="revolute">
    <parent link="foot"/><child link="upper"/><axis xyz="0 0 1"/>
    <limit lower="-1.5707963267948966" upper="1.5707963267948966" effort="10" velocity="2"/>
  </joint>
  <joint name="lift" type="prismatic">
    <parent link="upper"/><child link="mast"/><axis xyz="0 0 1"/>
    <limit lower="0" upper="0.4" effort="10" velocity="2"/>
  </joint>
  <joint name="elbow" type="continuous">
    <parent link="mast"/><child link="lower"/><origin xyz="1 0 0"/><axis xyz="0 0 1"/>
  </joint>
  <joint name="wrist" type="fixed">
    <parent link="lower"/><child link="hand"/><origin xyz="0.5 0 0"/>
  </joint>
  <joint name="grip" type="continuous">
    <parent link="hand"/><child link="finger"/><axis xyz="0 0 1"/><mimic joint="elbow" multiplier="-1"/>
  </joint>
</robot>
"#;

/// A made-up STL file, a corner with a tip at 40, 10, 20: four triangles.
pub const BRACKET_FILE: &str = "solid bracket
facet normal 0 0 -1
outer loop
vertex 0 0 0
vertex 0 20 0
vertex 40 10 20
endloop
endfacet
facet normal 0 0 1
outer loop
vertex 0 0 0
vertex 40 10 20
vertex 0 10 20
endloop
endfacet
facet normal 0 1 0
outer loop
vertex 0 20 0
vertex 0 10 20
vertex 40 10 20
endloop
endfacet
facet normal -1 0 0
outer loop
vertex 0 0 0
vertex 0 10 20
vertex 0 20 0
endloop
endfacet
endsolid bracket
";

/// A robot file with `joints` joints in a row, `j1` the first, each turning about Z without an end.
#[must_use]
pub fn chain(joints: u16) -> String {
    let part = |joint: u16| {
        let parent = joint - 1;
        format!(
            "<link name=\"p{joint}\"/><joint name=\"j{joint}\" type=\"continuous\"><parent link=\"p{parent}\"/><child link=\"p{joint}\"/>\
             <axis xyz=\"0 0 1\"/></joint>"
        )
    };
    let parts: String = (1..=joints).map(part).collect();
    format!("<robot name=\"chain\"><link name=\"p0\"/>{parts}</robot>")
}

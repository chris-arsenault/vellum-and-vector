-- Three published maps. Two owned by the same subject, one by another.
INSERT INTO map.revisions(map_id, revision, complete, world_id, name, primary_space_id,
 profile, region_level, region_next_area, region_subdivision, region_minimum_width, region_enabled,
 footprint, bounds, parent_map_id, parent_revision)
SELECT ('00000000-0000-0000-0000-00000000000'||n)::uuid,
 '00000000-0000-0000-0000-000000000010', true,
 '00000000-0000-0000-0000-000000000001','Island '||n,
 '00000000-0000-0000-0000-000000000020','world',0,100,2,1,true,
 ST_MakeEnvelope(0,0,10,10,0),ARRAY[0,0,10,10],
 CASE WHEN n>1 THEN '00000000-0000-0000-0000-000000000001'::uuid END,
 CASE WHEN n>1 THEN '00000000-0000-0000-0000-000000000010'::uuid END
FROM generate_series(1,3) n;
INSERT INTO map.heads SELECT map_id,revision FROM map.revisions;
INSERT INTO map.owners(map_id,subject) SELECT map_id,CASE name WHEN 'Island 3' THEN 'other' ELSE 'reader' END FROM map.revisions;
INSERT INTO map.spaces SELECT map_id,revision,0,primary_space_id,NULL,bounds,1,0.001,NULL,ARRAY[0,0,0],0,NULL FROM map.revisions;
INSERT INTO map.layers SELECT map_id,revision,0,'rivers',primary_space_id,'Rivers',bounds,'{}',1,
 'water','application/geo+json',NULL,NULL,NULL,'{}','{}',ARRAY['Water'],true,NULL,'{}','{}',ARRAY[2] FROM map.revisions;
